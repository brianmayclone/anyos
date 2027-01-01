// SPDX-License-Identifier: MIT
//! Kernel functions that the graphics drivers of the card makers import beyond
//! those of other drivers: resources, queues, page lists, processes, sections.
//!
//! A driver sees one process, the system. What would reach into programs or
//! change security answers with an error, never with a success it has not had.
mod processors;
pub(super) mod work;

use super::{
    context, identities, kernel, library,
    memory::{self, Run},
    ndis::describe,
    storport::{field, set},
    system,
    wdf::{call, host},
    wdm,
};
use crate::{
    arch::x86::{pad_host, pit},
    drivers::{pci, pci_msi},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, format, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;
const NOT_FOUND: u32 = 0xc000_0034;
const BAD_HANDLE: u32 = 0xc000_0008;
const NO_PROCESS: u32 = 0xc000_000b; // STATUS_INVALID_CID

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

// ---- ERESOURCE ------------------------------------------------------------------------
// The structure is opaque to drivers. Who holds what is kept here.
struct Hold {
    resource: u64,
    owner: u64,
    shared: bool,
    count: u32,
}
static HOLDS: Spinlock<Vec<Hold>> = Spinlock::new(Vec::new());
/// What lies in the image of a driver that has ended: a later one may have its own at the
/// same address, and would wait for a thread that is gone. How many locks and events
pub(super) fn forget_range(at: u64, bytes: u64) -> (usize, usize) {
    fn take<T>(list: &Spinlock<Vec<T>>, inside: impl Fn(&T) -> bool) -> usize {
        let mut list = list.lock();
        let before = list.len();
        list.retain(|e| !inside(e));
        before - list.len()
    }
    let inside = |address: u64| address.wrapping_sub(at) < bytes;
    (take(&HOLDS, |h| inside(h.resource)), take(&EVENTS, |e| inside(*e)))
}
fn me() -> u64 {
    scheduler::current_tid().into()
}
fn try_hold(resource: u64, shared: bool) -> bool {
    let (mut holds, me) = (HOLDS.lock(), me());
    if let Some(own) = holds.iter_mut().find(|h| h.resource == resource && h.owner == me) {
        // An exclusive owner may also take it shared. The other way round, a
        // reader waits for itself, as in Windows.
        if own.shared && !shared {
            return false;
        }
        own.count += 1;
        return true;
    }
    if holds.iter().any(|h| h.resource == resource && !(h.shared && shared)) {
        return false;
    }
    holds.push(Hold { resource, owner: me, shared, count: 1 });
    true
}
fn hold(resource: u64, wait: u8, shared: bool) -> u8 {
    context::wait((wait == 0).then_some(0), || try_hold(resource, shared)).into()
}
unsafe extern "win64" fn resource_new(p: *mut u8) -> u32 {
    // A driver that ended may have held one at the same place.
    HOLDS.lock().retain(|h| h.resource != p as u64);
    p.write_bytes(0, 0x68);
    OK
}
extern "win64" fn resource_delete(p: u64) -> u32 {
    HOLDS.lock().retain(|h| h.resource != p);
    OK
}
extern "win64" fn resource_exclusive(p: u64, wait: u8) -> u8 {
    hold(p, wait, false)
}
extern "win64" fn resource_shared(p: u64, wait: u8) -> u8 {
    hold(p, wait, true)
}
extern "win64" fn resource_enter(p: u64) -> u64 {
    hold(p, 1, false);
    0
}
fn drop_hold(resource: u64, owner: Option<u64>) {
    let (mut holds, me) = (HOLDS.lock(), me());
    let of = |who: u64| move |h: &Hold| h.resource == resource && h.owner == who;
    // Drivers name a thread by the address of its object, which is not known
    // here. Any owner that was not set by hand means the calling thread.
    let at = owner.and_then(|o| holds.iter().position(of(o))).or_else(|| holds.iter().position(of(me)));
    match at {
        Some(i) if holds[i].count > 1 => holds[i].count -= 1,
        Some(i) => {
            holds.swap_remove(i);
        }
        None => {
            drop(holds);
            crate::serial_println!("NT driver: released a resource it does not hold");
        }
    }
}
extern "win64" fn resource_release(p: u64) {
    drop_hold(p, None);
}
extern "win64" fn resource_release_for(p: u64, owner: u64) {
    drop_hold(p, Some(owner));
}
extern "win64" fn resource_to_shared(p: u64) {
    let (mut holds, me) = (HOLDS.lock(), me());
    if let Some(h) = holds.iter_mut().find(|h| h.resource == p && h.owner == me) {
        h.shared = true;
    }
}
extern "win64" fn resource_owner(p: u64, owner: u64, _flags: u32) {
    let (mut holds, me) = (HOLDS.lock(), me());
    if let Some(h) = holds.iter_mut().find(|h| h.resource == p && h.owner == me) {
        h.owner = owner;
    }
}
fn held(p: u64, exclusive: bool) -> u32 {
    let (holds, me) = (HOLDS.lock(), me());
    let own = holds.iter().find(|h| h.resource == p && h.owner == me && !(exclusive && h.shared));
    own.map_or(0, |h| h.count)
}
extern "win64" fn resource_is_exclusive(p: u64) -> u8 {
    (held(p, true) != 0).into()
}
extern "win64" fn resource_is_shared(p: u64) -> u32 {
    held(p, false)
}

// ---- KQUEUE: header, list of entries at 0x18, their number as the state ----------------
unsafe extern "win64" fn queue_new(p: *mut u8, _threads: u32) {
    p.write_bytes(0, 0x40);
    kernel::object(p, 4, 0x18, 0);
    let list = p.add(0x18) as u64;
    set(p, 0x18, [list, list]);
}
unsafe fn queue_put(p: *mut u8, entry: *mut u8, first: bool) -> i32 {
    let head = p.add(0x18);
    let (last, next): (*mut u8, *mut u8) =
        if first { (head, field(head, 0)) } else { (field(head, 8), head) };
    set(entry, 0, [next, last]);
    set(last, 0, entry);
    set(next, 8, entry);
    let old = field::<i32>(p, 4);
    set(p, 4, old + 1);
    old
}
unsafe extern "win64" fn queue_last(p: *mut u8, entry: *mut u8) -> i32 {
    queue_put(p, entry, false)
}
unsafe extern "win64" fn queue_first(p: *mut u8, entry: *mut u8) -> i32 {
    queue_put(p, entry, true)
}
/// The entry, or STATUS_TIMEOUT in place of its address
unsafe extern "win64" fn queue_take(p: *mut u8, _mode: u8, limit: *const i64) -> u64 {
    let head = p.add(0x18);
    if !context::wait(kernel::limit(limit), || field::<i32>(p, 4) > 0) {
        return 0x102;
    }
    let entry: *mut u8 = field(head, 0);
    let next: *mut u8 = field(entry, 0);
    set(head, 0, next);
    set(next, 8, head);
    set(p, 4, field::<i32>(p, 4) - 1);
    entry as u64
}
/// All entries that are left, linked in a ring without the queue
unsafe extern "win64" fn queue_end(p: *mut u8) -> u64 {
    let head = p.add(0x18);
    let (first, last): (*mut u8, *mut u8) = (field(head, 0), field(head, 8));
    if first == head {
        return 0;
    }
    set(last, 0, first);
    set(first, 8, last);
    set(head, 0, [head, head]);
    set(p, 4, 0i32);
    first as u64
}

// ---- events, deferred calls, work items -------------------------------------------------
unsafe extern "win64" fn event_state(p: *const u8) -> i32 {
    field(p, 4)
}
unsafe extern "win64" fn dpc_new(p: *mut u8, run: u64, argument: u64) {
    kernel::init_dpc(p, run, argument);
}
extern "win64" fn dpc_remove(p: u64) -> u8 {
    context::withdraw(p as usize).into()
}
/// A pulse sets the event for those who wait now. Waiting threads look for
/// themselves, so it stays set until the first one saw it.
unsafe extern "win64" fn event_pulse(p: *mut u8) -> i32 {
    let old = field(p, 4);
    kernel::set_event(p);
    context::outside(|| context::pause(2));
    kernel::reset_event(p);
    old
}
unsafe extern "win64" fn event_new(handle: *mut u64, _access: u32, _names: u64, kind: u32, set: u8) -> u32 {
    let p = memory::allocate(0x18);
    if p.is_null() {
        return NO_MEMORY;
    }
    kernel::object(p, (kind & 1) as u8, 0x18, set.into());
    EVENTS.lock().push(p as u64);
    handle.write(p as u64);
    OK
}
/// Events whose handle is the address of the object
static EVENTS: Spinlock<Vec<u64>> = Spinlock::new(Vec::new());
fn event(handle: u64) -> Option<*mut u8> {
    EVENTS.lock().contains(&handle).then_some(handle as *mut u8)
}
unsafe extern "win64" fn event_reset(handle: u64, old: *mut i32) -> u32 {
    let Some(p) = event(handle) else { return BAD_HANDLE };
    if !old.is_null() {
        old.write(field(p, 4));
    }
    kernel::reset_event(p);
    OK
}
unsafe extern "win64" fn event_wait(handle: u64, _alert: u8, limit: *const i64) -> u32 {
    let Some(p) = event(handle) else { return BAD_HANDLE };
    if context::wait(kernel::limit(limit), || kernel::take(p)) { OK } else { 0x102 }
}
unsafe extern "win64" fn timer_late(p: u64, due: i64, period: u32, _late: u32, dpc: u64) -> u8 {
    wdm::find("KeSetTimerEx").map_or(0, |set| call!(set, p, due, period, dpc) as u8)
}

/// Configuration space. A driver may read that of every device, as bridges
/// above its card matter to it, and change that of its own only.
unsafe fn config(kind: u32, bus: u32, slot: u32, data: *mut u8, offset: u32, bytes: u32, write: bool) -> u32 {
    let (Ok(bus), Some(end)) = (u8::try_from(bus), pci_msi::ecam::access_end(offset, bytes, write)) else { return 0 };
    let (device, function) = ((slot & 31) as u8, (slot >> 5 & 7) as u8);
    let own = &host().device;
    let mine = (own.bus, own.device, own.function) == (bus, device, function);
    if kind != 4 || data.is_null() || (write && !mine) {
        return 0;
    }
    let mut at = offset;
    while at < end {
        let width = [4u32, 2, 1].into_iter().find(|w| at % w == 0 && at + w <= end).unwrap_or(1);
        let (place, mut raw) = (data.add((at - offset) as usize), [0u8; 4]);
        if write {
            raw[..width as usize].copy_from_slice(core::slice::from_raw_parts(place, width as usize));
        }
        let value = write.then(|| u32::from_le_bytes(raw));
        let read = match value {
            Some(_) => pci::config_access(bus, device, function, at as u8, width as u8, value),
            None => pci_msi::pcie_config_read(bus, device, function, at as u16, width as u8),
        };
        let Some(read) = read else { return at - offset };
        if !write {
            place.copy_from_nonoverlapping(read.to_le_bytes().as_ptr(), width as usize);
        }
        at += width;
    }
    bytes
}
unsafe extern "win64" fn config_read(kind: u32, bus: u32, slot: u32, data: *mut u8, offset: u32, bytes: u32) -> u32 {
    let answer = config(kind, bus, slot, data, offset, bytes, false);
    if super::trace::on() && answer >= 4 && field::<u32>(data, 0) != u32::MAX {
        crate::serial_println!("NT answer HalGetBusDataByOffset {:#x} from {:#x}", field::<u32>(data, 0), offset);
    }
    answer
}
unsafe extern "win64" fn config_write(kind: u32, bus: u32, slot: u32, data: *mut u8, offset: u32, bytes: u32) -> u32 {
    config(kind, bus, slot, data, offset, bytes, true)
}
/// Drivers get no asynchronous calls. They must handle a refused one.
unsafe extern "win64" fn apc_new(p: *mut u8) {
    p.write_bytes(0, 0x58);
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn thread_for(
    _object: u64,
    handle: u64,
    access: u32,
    attributes: u64,
    process: u64,
    client: u64,
    routine: u64,
    argument: u64,
) -> u32 {
    let Some(create) = kernel::find("PsCreateSystemThread") else { return UNSUPPORTED };
    call!(create, handle, access, attributes, process, client, routine, argument) as u32
}

// ---- memory -----------------------------------------------------------------------------
static HIGHEST_USER: u64 = 0x7fff_fffe_ffff;
static USER_PROBE: u64 = 0x7fff_ffff_0000;
/// Pages for a list. They lie side by side, so the list is mapped from the
/// start. Without a run of that size the driver gets fewer, as documented,
/// unless it asked for all or nothing.
unsafe extern "win64" fn pages_new(
    _lowest: u64,
    highest: u64,
    _skip: u64,
    bytes: usize,
    _cache: u32,
    flags: u32,
) -> *mut u8 {
    let mut bytes = bytes.next_multiple_of(4096);
    while bytes != 0 && bytes <= 1 << 30 {
        let address = system::contiguous(bytes, 0, highest, 0, 1);
        if address != 0 {
            let p = memory::allocate(0x30 + bytes / 4096 * 8);
            if p.is_null() {
                system::contiguous_free(address, 0, 1);
            } else {
                describe(p, address, bytes as u32);
            }
            return p;
        }
        if flags & 4 != 0 {
            break;
        }
        bytes = (bytes / 2).next_multiple_of(4096);
        if bytes == 4096 {
            break;
        }
    }
    core::ptr::null_mut()
}
unsafe extern "win64" fn pages_free(mdl: *mut u8) {
    system::contiguous_free(field(mdl, 0x18), 0, 1);
    set(mdl, 0x18, 0u64);
    set(mdl, 0x0a, 0u16);
}
unsafe extern "win64" fn plain_new(bytes: usize) -> u64 {
    system::contiguous(bytes, 0, u64::MAX, 0, 0)
}
unsafe extern "win64" fn plain_free(address: u64, _bytes: usize) {
    system::contiguous_free(address, 0, 0);
}
/// A list for a part of what another one names
unsafe extern "win64" fn pages_part(from: *const u8, to: *mut u8, address: u64, bytes: u32) {
    let start = field::<u64>(from, 0x20) + u64::from(field::<u32>(from, 0x2c));
    let offset = address.wrapping_sub(start);
    let whole = u64::from(field::<u32>(from, 0x28));
    let bytes = if bytes == 0 { whole.saturating_sub(offset) as u32 } else { bytes };
    if offset > whole || u64::from(bytes) > whole - offset {
        context::abandon("driver asked for a part outside a page list");
    }
    let next: u64 = field(to, 0);
    describe(to, field::<u64>(from, 0x18) + offset, bytes);
    set(to, 0, next);
}
/// Start and length of all memory. An empty entry ends the list, which the
/// driver frees.
unsafe extern "win64" fn all_memory() -> *mut u8 {
    let ranges = super::firmware::joined(&pad_host::usable());
    let p = memory::allocate((ranges.len() + 1) * 16);
    if !p.is_null() {
        for (i, (start, bytes)) in ranges.iter().enumerate() {
            set(p, i * 16, [*start, *bytes]);
        }
    }
    p
}
/// Lists are always mapped, so a reserved range only has to be a name.
extern "win64" fn range_new(_bytes: usize, _tag: u32) -> u64 {
    Run::new(1).map_or(0, |run| {
        let address = run.ptr as u64;
        RANGES.lock().push(run);
        address
    })
}
static RANGES: Spinlock<Vec<Run>> = Spinlock::new(Vec::new());
extern "win64" fn range_free(address: u64, _tag: u32) {
    RANGES.lock().retain(|r| r.ptr as u64 != address);
}
unsafe extern "win64" fn range_map(_range: u64, _tag: u32, mdl: *const u8, _cache: u32) -> u64 {
    field(mdl, 0x18)
}

// ---- processes, names, numbers -------------------------------------------------------------
extern "win64" fn system_number() -> u64 {
    4
}
unsafe extern "win64" fn process_find(_number: u64, out: *mut u64) -> u32 {
    out.write(0);
    NO_PROCESS
}
/// The token of everybody. `wddm/tokens.rs` answers questions about it.
static TOKEN: [u64; 8] = [0; 8];
pub(super) extern "win64" fn token() -> u64 {
    TOKEN.as_ptr() as u64
}
static BUGCHECK: [u64; 5] = [0; 5];
unsafe extern "win64" fn unique(out: *mut u8) -> u32 {
    crate::crypto::random::fill_random(core::slice::from_raw_parts_mut(out, 16));
    // Version 4, variant 1 of RFC 9562
    out.add(7).write(out.add(7).read() & 15 | 0x40);
    out.add(8).write(out.add(8).read() & 0x3f | 0x80);
    OK
}
unsafe extern "win64" fn local_number(out: *mut u64) -> u32 {
    static NEXT: AtomicU64 = AtomicU64::new(0x1_0000);
    out.write_unaligned(NEXT.fetch_add(1, Ordering::Relaxed));
    OK
}
unsafe extern "win64" fn cookie(_run: u64, _altitude: u64, _driver: u64, _context: u64, out: *mut u64) -> u32 {
    out.write(1);
    OK
}
extern "win64" fn run_time() -> u64 {
    pit::elapsed_100ns()
}
unsafe extern "win64" fn copy_time(from: *const u64, out: *mut u64) {
    out.write(from.read());
}
extern "win64" fn version_known(major: u8, _minor: u8) -> u8 {
    (major <= 6).into()
}
extern "win64" fn same(device: u64) -> u64 {
    device
}
unsafe fn text_new(out: *mut u8, text: &[u16]) -> bool {
    let bytes = text.len() * 2;
    let p = memory::allocate(bytes + 2);
    if !p.is_null() {
        p.copy_from_nonoverlapping(text.as_ptr().cast(), bytes);
        set(out, 0, bytes as u16);
        set(out, 2, bytes as u16 + 2);
        set(out, 8, p as u64);
    }
    !p.is_null()
}
unsafe extern "win64" fn text_copy(out: *mut u8, text: *const u16) -> u8 {
    let n = (0..32_766).find(|i| *text.add(*i) == 0).unwrap_or(32_766);
    text_new(out, core::slice::from_raw_parts(text, n)).into()
}
unsafe extern "win64" fn sid_text(out: *mut u8, sid: *const u8, allocate: u8) -> u32 {
    if sid.read() & 15 != 1 || sid.add(1).read() > 15 {
        return 0xc000_0078;
    }
    let authority = (2..8).fold(0u64, |n, i| n << 8 | u64::from(sid.add(i).read()));
    let mut text = format!("S-1-{authority}");
    for i in 0..usize::from(sid.add(1).read()) {
        text.push_str(&format!("-{}", field::<u32>(sid, 8 + i * 4)));
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    if allocate != 0 {
        return if text_new(out, &wide) { OK } else { NO_MEMORY };
    }
    if usize::from(field::<u16>(out, 2)) < wide.len() * 2 {
        return 0x8000_0005; // STATUS_BUFFER_OVERFLOW
    }
    field::<*mut u8>(out, 8).copy_from_nonoverlapping(wide.as_ptr().cast(), wide.len() * 2);
    set(out, 0, wide.len() as u16 * 2);
    OK
}

/// The exported variable holds the address of the table.
fn identities() -> usize {
    static TABLE: Spinlock<Option<&'static u64>> = Spinlock::new(None);
    let mut table = TABLE.lock();
    let place = table.get_or_insert_with(|| Box::leak(Box::new(identities::table().as_ptr() as u64)));
    *place as *const u64 as usize
}
static KIND: u64 = 0;
unsafe extern "win64" fn list_first(head: *const u64) -> u64 {
    head.add(1).read() & !15
}
// The kernel is built without floating point, so the argument stays in the
// register where the driver put it.
core::arch::global_asm!("anyos_nt_sqrt:", "sqrtsd xmm0, xmm0", "ret");
unsafe extern "C" {
    fn anyos_nt_sqrt();
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "MmHighestUserAddress" => &raw const HIGHEST_USER as usize,
        "MmUserProbeAddress" => &raw const USER_PROBE as usize,
        "KiBugCheckData" => BUGCHECK.as_ptr() as usize,
        "SeExports" => identities(),
        "ExSemaphoreObjectType" | "IoDeviceObjectType" | "PsProcessType" => &raw const KIND as usize,
        "ExpInterlockedFlushSList" => library::list_flush as *const () as usize,
        "FirstEntrySList" => list_first as *const () as usize,
        "sqrt" => anyos_nt_sqrt as *const () as usize,
        "HalGetBusDataByOffset" => config_read as *const () as usize,
        "HalSetBusDataByOffset" => config_write as *const () as usize,
        "IoBuildPartialMdl" => pages_part as *const () as usize,
        "MmGetPhysicalMemoryRanges" => all_memory as *const () as usize,
        "KePulseEvent" => event_pulse as *const () as usize,
        "KeSetCoalescableTimer" => timer_late as *const () as usize,
        "ZwCreateEvent" => event_new as *const () as usize,
        "ZwResetEvent" => event_reset as *const () as usize,
        "ZwWaitForSingleObject" => event_wait as *const () as usize,
        "ExInitializeResourceLite" => resource_new as *const () as usize,
        "ExDeleteResourceLite" => resource_delete as *const () as usize,
        "ExAcquireResourceExclusiveLite" => resource_exclusive as *const () as usize,
        "ExAcquireResourceSharedLite" | "ExAcquireSharedStarveExclusive" => {
            resource_shared as *const () as usize
        }
        "ExEnterCriticalRegionAndAcquireResourceExclusive" => resource_enter as *const () as usize,
        "ExReleaseResourceLite" | "ExReleaseResourceAndLeaveCriticalRegion" => {
            resource_release as *const () as usize
        }
        "ExReleaseResourceForThreadLite" => resource_release_for as *const () as usize,
        "ExConvertExclusiveToSharedLite" => resource_to_shared as *const () as usize,
        "ExSetResourceOwnerPointerEx" => resource_owner as *const () as usize,
        "ExIsResourceAcquiredExclusiveLite" => resource_is_exclusive as *const () as usize,
        "ExIsResourceAcquiredSharedLite" => resource_is_shared as *const () as usize,
        "ExAcquireFastMutex" | "ExAcquireFastMutexUnsafe" => return system::find("KeAcquireGuardedMutex"),
        "ExReleaseFastMutex" | "ExReleaseFastMutexUnsafe" => return system::find("KeReleaseGuardedMutex"),
        "ExInitializePagedLookasideList" => return system::find("ExInitializeNPagedLookasideList"),
        "ExDeletePagedLookasideList" => return system::find("ExDeleteNPagedLookasideList"),
        "KeInitializeQueue" => queue_new as *const () as usize,
        "KeInsertQueue" => queue_last as *const () as usize,
        "KeInsertHeadQueue" => queue_first as *const () as usize,
        "KeRemoveQueue" => queue_take as *const () as usize,
        "KeRundownQueue" => queue_end as *const () as usize,
        "KeReadStateEvent" => event_state as *const () as usize,
        "KeInitializeThreadedDpc" => dpc_new as *const () as usize,
        "KeRemoveQueueDpc" => dpc_remove as *const () as usize,
        "KeInitializeApc" => apc_new as *const () as usize,
        "IoInitializeWorkItem" => work::initialize as *const () as usize,
        "IoUninitializeWorkItem" => work::uninitialize as *const () as usize,
        "IoSizeofWorkItem" => work::size as *const () as usize,
        "IoCreateSystemThread" => thread_for as *const () as usize,
        "IoGetDeviceAttachmentBaseRef" => same as *const () as usize,
        "IoIsWdmVersionAvailable" => version_known as *const () as usize,
        "MmAllocatePagesForMdlEx" => pages_new as *const () as usize,
        "MmFreePagesFromMdl" => pages_free as *const () as usize,
        "MmAllocateNonCachedMemory" => plain_new as *const () as usize,
        "MmFreeNonCachedMemory" => plain_free as *const () as usize,
        "MmAllocateMappingAddress" => range_new as *const () as usize,
        "MmFreeMappingAddress" => range_free as *const () as usize,
        "MmMapLockedPagesWithReservedMapping" => range_map as *const () as usize,
        "PsGetProcessId" => system_number as *const () as usize,
        "PsLookupProcessByProcessId" => process_find as *const () as usize,
        "PsReferencePrimaryToken" => token as *const () as usize,
        "ExUuidCreate" => unique as *const () as usize,
        "ZwAllocateLocallyUniqueId" => local_number as *const () as usize,
        "CmRegisterCallbackEx" => cookie as *const () as usize,
        "KeQueryUnbiasedInterruptTime" => run_time as *const () as usize,
        "ExLocalTimeToSystemTime" => copy_time as *const () as usize,
        "RtlCreateUnicodeString" => text_copy as *const () as usize,
        "RtlConvertSidToUnicodeString" => sid_text as *const () as usize,
        "KeQueryActiveProcessors" => processors::active as *const () as usize,
        "KeQueryMaximumProcessorCount" => processors::maximum as *const () as usize,
        // No debugger, a lock is always free inside the gate
        "KdRefreshDebuggerNotPresent"
        | "KeTryToAcquireSpinLockAtDpcLevel" => one as *const () as usize,
        // Nothing to do, nothing found, or refused: no asynchronous calls, no
        // administrator, no caches emptied, no callers recorded
        "KeInsertQueueApc"
        | "EtwProviderEnabled"
        | "ExGetPreviousMode"
        | "KeInvalidateAllCaches"
        | "KeSetImportanceDpc"
        | "KeStackAttachProcess"
        | "KeUnstackDetachProcess"
        | "MmLockPagableSectionByHandle"
        | "MmSecureVirtualMemory"
        | "MmUnsecureVirtualMemory"
        | "MmUnmapReservedMapping"
        | "CmUnRegisterCallback"
        | "PsChargePoolQuota"
        | "PsReturnPoolQuota"
        | "PsDereferenceImpersonationToken"
        | "PsDereferencePrimaryToken"
        | "PsReferenceImpersonationToken"
        | "PsSetCreateThreadNotifyRoutine"
        | "PsRemoveCreateThreadNotifyRoutine"
        | "PsSetLoadImageNotifyRoutine"
        | "PsRemoveLoadImageNotifyRoutine"
        | "SeTokenIsAdmin" => zero as *const () as usize,
        "RtlCaptureStackBackTrace" => super::seh::capture_calls as *const () as usize,
        "ZwOpenSection" => not_found as *const () as usize,
        "FsRtlRegisterFileSystemFilterCallbacks"
        | "IoEnumerateDeviceObjectList"
        | "ObOpenObjectByPointer"
        | "RtlVolumeDeviceToDosName"
        | "SeCaptureSecurityDescriptor"
        | "SeQueryInformationToken"
        | "ZwAllocateVirtualMemory"
        | "ZwCreateSection"
        | "ZwDuplicateObject"
        | "ZwFreeVirtualMemory"
        | "ZwMapViewOfSection"
        | "ZwOpenProcess"
        | "ZwOpenProcessTokenEx"
        | "ZwQueryInformationProcess"
        | "ZwQueryInformationToken"
        | "ZwQueryVirtualMemory"
        | "ZwSetSecurityObject"
        | "ZwUnmapViewOfSection" => unsupported as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
