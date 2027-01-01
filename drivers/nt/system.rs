// SPDX-License-Identifier: MIT
//! Kernel functions with access to the system: files, timers, memory for
//! devices, work items, clocks and notifications.
//!
//! Drivers read files from their own package and write none. Notifications,
//! counters and crash reports are accepted, but nothing here produces or
//! reads them.
use super::{
    context::{self, Context, Domain},
    kernel,
    library,
    memory::{self, Run},
    ndis::{describe, pieces},
    objects::unicode,
    storport::{field, set},
    wdf::call,
};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::{string::String, vec::Vec};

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

// ---- files --------------------------------------------------------------------------
struct File {
    handle: u64,
    data: Vec<u8>,
    position: usize,
    folder: bool,
}
static FILES: Spinlock<Vec<File>> = Spinlock::new(Vec::new());
fn keep(data: Vec<u8>, folder: bool) -> u64 {
    let mut files = FILES.lock();
    let handle = (1..).map(|i| 0x4_0000 + i * 4).find(|h| files.iter().all(|f| f.handle != *h));
    let handle = handle.unwrap_or(0);
    files.push(File { handle, data, position: 0, folder });
    handle
}
unsafe extern "win64" fn close(handle: u64) -> u32 {
    FILES.lock().retain(|f| f.handle != handle);
    OK
}
/// Only the last part of a path counts. It names a file of the package.
unsafe fn open(out: *mut u64, object: *const u8, status: *mut u64, write: bool) -> u32 {
    let path = unicode(field(object, 0x10));
    let name = path.rsplit(['\\', '/']).next().unwrap_or("");
    let plain = !name.is_empty() && !name.starts_with('.') && !name.contains(':');
    let result = if write {
        Err(DENIED)
    } else {
        plain.then(|| super::package_file(name)).flatten().ok_or(NOT_FOUND)
    };
    let code = match result {
        Ok(data) => {
            out.write(keep(data, false));
            OK
        }
        Err(code) => {
            crate::serial_println!("NT driver: file {} refused with {:#x}", name, code);
            code
        }
    };
    if !status.is_null() {
        status.write(code.into());
        status.add(1).write(u64::from(code == OK)); // opened
    }
    code
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn create_file(
    out: *mut u64,
    _access: u32,
    object: *const u8,
    status: *mut u64,
    _size: u64,
    _attributes: u32,
    _share: u32,
    disposition: u32,
    _options: u32,
    _ea: u64,
    _ea_bytes: u32,
) -> u32 {
    // Replacing, creating and truncating change the file.
    open(out, object, status, matches!(disposition, 0 | 2 | 4 | 5))
}
unsafe extern "win64" fn open_file(
    out: *mut u64,
    _access: u32,
    object: *const u8,
    status: *mut u64,
    _share: u32,
    _options: u32,
) -> u32 {
    open(out, object, status, false)
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn read_file(
    handle: u64,
    event: *mut u8,
    _apc: u64,
    _context: u64,
    status: *mut u64,
    out: *mut u8,
    bytes: u32,
    offset: *const i64,
    _key: u64,
) -> u32 {
    let mut files = FILES.lock();
    let Some(f) = files.iter_mut().find(|f| f.handle == handle && !f.folder) else {
        return BAD_HANDLE;
    };
    // Minus two stands for the current position.
    let wanted = if offset.is_null() { -1 } else { offset.read() };
    let start = usize::try_from(wanted).unwrap_or(f.position);
    let n = f.data.len().saturating_sub(start).min(bytes as usize);
    let code = if n == 0 && bytes != 0 { 0xc000_0011 } else { OK }; // STATUS_END_OF_FILE
    if n > 0 {
        out.copy_from_nonoverlapping(f.data.as_ptr().add(start), n);
        f.position = start + n;
    }
    status.write(code.into());
    status.add(1).write(n as u64);
    drop(files);
    if event as u64 >= 0xffff_8000_0000_0000 {
        kernel::set_event(event);
    }
    code
}
unsafe extern "win64" fn query_file(
    handle: u64,
    status: *mut u64,
    out: *mut u8,
    bytes: u32,
    class: u32,
) -> u32 {
    let files = FILES.lock();
    let Some(f) = files.iter().find(|f| f.handle == handle) else { return BAD_HANDLE };
    // Basic, standard, position
    let need = match class {
        4 => 0x28,
        5 => 0x18,
        14 => 8,
        _ => return 0xc000_0003, // STATUS_INVALID_INFO_CLASS
    };
    if bytes < need {
        return TOO_SMALL;
    }
    out.write_bytes(0, need as usize);
    match class {
        4 => set(out, 0x20, if f.folder { 0x10u32 } else { 0x80 }),
        5 => {
            set(out, 0x00, f.data.len().next_multiple_of(4096) as u64);
            set(out, 0x08, f.data.len() as u64);
            set(out, 0x10, 1u32);
            set(out, 0x15, u8::from(f.folder));
        }
        _ => set(out, 0, f.position as u64),
    }
    status.write(OK.into());
    status.add(1).write(need.into());
    OK
}
unsafe extern "win64" fn change_file(
    handle: u64,
    status: *mut u64,
    from: *const u8,
    bytes: u32,
    class: u32,
) -> u32 {
    let mut files = FILES.lock();
    let Some(f) = files.iter_mut().find(|f| f.handle == handle) else { return BAD_HANDLE };
    if class != 14 || bytes < 8 {
        return DENIED;
    }
    f.position = field::<i64>(from, 0).max(0) as usize;
    status.write(OK.into());
    status.add(1).write(0);
    OK
}
unsafe extern "win64" fn driver_folder(_driver: u64, _kind: u32, _flags: u32, out: *mut u64) -> u32 {
    out.write(keep(Vec::new(), true));
    OK
}
unsafe extern "win64" fn driver_path(_driver: u64, out: *mut u8) -> u32 {
    let path = "\\SystemRoot\\System32\\drivers\\driver.sys";
    let text: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let p = memory::allocate(text.len() * 2);
    if p.is_null() {
        return NO_MEMORY;
    }
    p.copy_from_nonoverlapping(text.as_ptr().cast(), text.len() * 2);
    set(out, 0, text.len() as u16 * 2 - 2);
    set(out, 2, text.len() as u16 * 2);
    set(out, 8, p as u64);
    OK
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
}
fn with_timer<T>(key: u64, f: impl FnOnce(&mut Timer) -> T) -> Option<T> {
    let domain = context::domain()?;
    let mut timers = domain.timers.lock();
    timers.iter_mut().find(|t| t.key == key).map(f)
}
extern "win64" fn timer_allocate(run: u64, argument: u64, _attributes: u32) -> u64 {
    let key = memory::allocate(16) as u64;
    if let (Some(domain), true) = (context::domain(), key != 0) {
        domain.timers.lock().push(Timer { key, run, argument, due: 0, period: 0 });
    }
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
    timers.push(Timer { key: device, run, argument, due: 0, period: SECOND });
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
            t.due = if t.period != 0 { now + t.period } else { 0 };
            *t
        })
        .collect()
    };
    for t in &ready {
        context.at(2, || call!(t.run, t.key, t.argument));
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
extern "win64" fn clock_step() -> u32 {
    156_250
}
unsafe extern "win64" fn resolutions(longest: *mut u32, shortest: *mut u32, now: *mut u32) {
    for (out, v) in [(longest, 156_250), (shortest, 10_000), (now, 10_000)] {
        out.write(v);
    }
}
extern "win64" fn resolution() -> u32 {
    10_000
}
extern "win64" fn thread_number() -> u64 {
    scheduler::current_tid().into()
}

// ---- work items ----------------------------------------------------------------------------------
/// Device object, then the routine and its argument
unsafe extern "win64" fn work_allocate(device: u64) -> *mut u8 {
    let p = memory::allocate(0x20);
    if !p.is_null() {
        set(p, 0, device);
    }
    p
}
unsafe extern "win64" fn work_queue(p: *mut u8, run: u64, _queue: u32, argument: u64) {
    set(p, 0x08, run);
    set(p, 0x10, argument);
    match context::domain() {
        Some(domain) => super::workers::push(domain, p as u64),
        None => crate::serial_println!("NT driver: work item without a device"),
    }
}
pub(super) unsafe fn work_run(p: *mut u8) {
    // The driver frees the item in its routine.
    let argument: u64 = field(p, 0x10);
    super::trace::work("begins", argument);
    call!(field::<u64>(p, 0x08), field::<u64>(p, 0), argument, p);
    super::trace::work("ends", argument);
}

// ---- memory for devices -------------------------------------------------------------------------------
struct Given {
    run: Run,
    /// How often we look at it ourselves
    held: u32,
    ended: bool,
}
static RUNS: Spinlock<Vec<Given>> = Spinlock::new(Vec::new());
pub(super) unsafe extern "win64" fn contiguous(
    bytes: usize,
    _lowest: u64,
    highest: u64,
    boundary: u64,
    _cache: u32,
) -> u64 {
    let Some(run) = Run::new(bytes) else {
        crate::serial_println!("NT driver: no {:#x} bytes of memory in one piece", bytes);
        return 0;
    };
    let first = run.physical();
    let last = first + bytes as u64 - 1;
    let crossed = boundary != 0 && first / boundary != last / boundary;
    if last > highest || crossed {
        crate::serial_println!("NT driver: no memory below {:#x}", highest);
        return 0;
    }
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

pub(super) unsafe extern "win64" fn mdl_free(p: *mut u8) {
    memory::free(p);
}
extern "win64" fn pool3(_flags: u64, bytes: usize, _tag: u32, _more: u64, _count: u32) -> *mut u8 {
    memory::allocate(bytes)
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
extern "win64" fn cancel_unlock(level: u8) {
    context::lower(level);
}
extern "win64" fn raise_status(status: u32) -> ! {
    crate::serial_println!("NT driver: raised {:#x}", status);
    context::abandon("driver raised an exception")
}

// ---- system facts ------------------------------------------------------------------------------------------------
static BUILD: u32 = 0xf000_0000 | memory::BUILD;
static PROCESSORS: u32 = 1;
static WIDE: u32 = 1;
static KIND: u64 = 1;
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
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn device_notification(
    _kind: u32,
    _flags: u32,
    _data: u64,
    _driver: u64,
    _run: u64,
    _context: u64,
    out: *mut u64,
) -> u32 {
    registration(out)
}
/// No device offers an interface to others: a list with no entry
unsafe extern "win64" fn interfaces(_guid: u64, _device: u64, _flags: u32, out: *mut *mut u8) -> u32 {
    let p = memory::allocate(4);
    out.write(p);
    if p.is_null() { NO_MEMORY } else { OK }
}
unsafe extern "win64" fn new_interface(_device: u64, guid: *const u8, _name: u64, out: *mut u8) -> u32 {
    let name: String = alloc::format!("\\??\\anyos#{:08x}", field::<u32>(guid, 0));
    let text: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let p = memory::allocate(text.len() * 2);
    if p.is_null() {
        return NO_MEMORY;
    }
    p.copy_from_nonoverlapping(text.as_ptr().cast(), text.len() * 2);
    set(out, 0, text.len() as u16 * 2 - 2);
    set(out, 2, text.len() as u16 * 2);
    set(out, 8, p as u64);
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
        "PsThreadType" | "ExEventObjectType" => &raw const KIND as usize,
        "ZwCreateFile" => create_file as *const () as usize,
        "ZwOpenFile" => open_file as *const () as usize,
        "ZwReadFile" => read_file as *const () as usize,
        "ZwWriteFile" | "ZwCreateKey" => denied as *const () as usize,
        "ZwQueryInformationFile" => query_file as *const () as usize,
        "ZwSetInformationFile" => change_file as *const () as usize,
        "ZwClose" => close as *const () as usize,
        "IoGetDriverDirectory" => driver_folder as *const () as usize,
        "IoQueryFullDriverPath" => driver_path as *const () as usize,
        "ZwQueryFullAttributesFile"
        | "ZwOpenSymbolicLinkObject"
        | "IoGetDeviceObjectPointer"
        | "RtlQueryRegistryValues" => not_found as *const () as usize,
        // No key and no device can be opened, so no handle fits.
        "ZwSetValueKey" | "ZwDeleteValueKey" | "ZwDeviceIoControlFile"
        | "ZwQuerySymbolicLinkObject" => bad_handle as *const () as usize,
        "ZwEnumerateKey" | "ZwEnumerateValueKey" => no_entries as *const () as usize,
        "ZwQuerySystemInformation"
        | "IoWMIExecuteMethod"
        | "IoWMISetNotificationCallback"
        | "IoVolumeDeviceToDosName"
        | "IoConnectInterrupt"
        | "IoConnectInterruptEx"
        | "PoRequestPowerIrp"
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
        "ExQueryTimerResolution" => resolutions as *const () as usize,
        "ExSetTimerResolution" => resolution as *const () as usize,
        "KeQuerySystemTimePrecise" => system_time as *const () as usize,
        "KeQueryInterruptTimePrecise" => interrupt_time as *const () as usize,
        "ExSystemTimeToLocalTime" => copy_time as *const () as usize,
        "KeQueryTimeIncrement" => clock_step as *const () as usize,
        "PsGetCurrentThreadId" => thread_number as *const () as usize,
        "IoAllocateWorkItem" => work_allocate as *const () as usize,
        "IoQueueWorkItemEx" | "IoQueueWorkItem" => work_queue as *const () as usize,
        "IoFreeWorkItem" | "IoFreeMdl" => mdl_free as *const () as usize,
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
        "IoReleaseCancelSpinLock" => cancel_unlock as *const () as usize,
        "ExRaiseStatus" => raise_status as *const () as usize,
        "IoGetStackLimits" => stack_limits as *const () as usize,
        "KeQueryLogicalProcessorRelationship" => processor_relations as *const () as usize,
        "IoGetDeviceNumaNode" => node as *const () as usize,
        "RtlCaptureContext" => capture as *const () as usize,
        "PcwRegister" | "PcwCreateInstance" => registration as *const () as usize,
        "IoRegisterPlugPlayNotification" => device_notification as *const () as usize,
        "IoGetDeviceInterfaces" => interfaces as *const () as usize,
        "IoRegisterDeviceInterface" => new_interface as *const () as usize,
        // Registered or locked, as far as the driver can tell
        "KeRegisterBugCheckReasonCallback"
        | "KeDeregisterBugCheckReasonCallback"
        | "MmLockPagableDataSection" => one as *const () as usize,
        "MmUnlockPagableImageSection"
        | "PcwUnregister"
        | "PcwCloseInstance"
        | "IoUnregisterPlugPlayNotification"
        | "IoUnregisterPlugPlayNotificationEx"
        | "IoSetDeviceInterfaceState"
        | "ExNotifyCallback"
        | "WerLiveKernelCloseHandle"
        // Bytes of a crash dump, a request, or one to cancel: none
        | "KeCapturePersistentThreadState"
        | "IoBuildDeviceIoControlRequest"
        | "IoCancelIrp"
        // Memory stays in place, caches are coherent, one processor
        | "MmUnlockPages"
        | "MmUnmapLockedPages"
        | "KeFlushIoBuffers"
        | "KeSetSystemAffinityThreadEx"
        | "KeSetTargetProcessorDpcEx"
        | "IoReportInterruptActive"
        | "IoReportInterruptInactive"
        | "IoDisconnectInterrupt"
        | "IoDisconnectInterruptEx"
        | "PoStartNextPowerIrp"
        | "ObDereferenceObjectDeferDelete"
        | "ProbeForRead"
        | "ProbeForWrite" => zero as *const () as usize,
        _ => return super::library::find(name)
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
        "NmrProviderDetachClientComplete" | "CancelMibChangeNotify2" | "FreeMibTable" => zero as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
