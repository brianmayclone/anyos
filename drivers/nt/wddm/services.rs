// SPDX-License-Identifier: MIT
//! Smaller services that a display driver asks for: operations with a time
//! limit, reports, other devices, power, and memory that stays in one piece.
//! Layouts and meaning from Microsoft's public documentation of dispmprt.h and
//! d3dkmddi.h.
use super::super::{
    context, executive, firmware, kernel,
    storport::{field, set},
    system,
    wdf::call,
};
use super::{abi::interface as at, adapter, cardlists::Marks};
use crate::{arch::x86::{acpi_pm, pit}, drivers::pci, sync::spinlock::Spinlock};
use core::sync::atomic::Ordering;

const OK: u32 = 0;
const TIMEOUT: u32 = 0x102;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;

extern "win64" fn nothing() -> u32 {
    OK
}

// ---- operations with a time limit ---------------------------------------------------------
/// `DXGK_TIMED_OPERATION`
mod operation {
    pub const OWNER: usize = 0x08;
    pub const BY_SYSTEM: usize = 0x10;
    pub const LATE: usize = 0x11;
    pub const LIMIT: usize = 0x18;
    pub const START: usize = 0x20;
}
/// The sign has no meaning in these calls.
unsafe fn interval(p: *const i64) -> Option<u64> {
    (!p.is_null()).then(|| p.read_unaligned().unsigned_abs())
}
unsafe fn left(op: *const u8) -> u64 {
    let end = field::<u64>(op, operation::START).saturating_add(field(op, operation::LIMIT));
    end.saturating_sub(pit::elapsed_100ns())
}
unsafe extern "win64" fn timed_start(op: *mut u8, limit: *const i64, by_system: u8) -> u32 {
    let Some(limit) = interval(limit).filter(|_| !op.is_null()) else { return INVALID };
    set(op, operation::OWNER, 0u64);
    set(op, operation::BY_SYSTEM, by_system);
    set(op, operation::LATE, 0u8);
    set(op, operation::LIMIT, limit);
    set(op, operation::START, pit::elapsed_100ns());
    OK
}
/// Wait for a thing at most this long, and never beyond the operation.
unsafe fn timed(op: *mut u8, wish: Option<u64>, mut ready: impl FnMut() -> bool) -> u32 {
    if op.is_null() {
        return INVALID;
    }
    let left = left(op);
    let limit = wish.map_or(left, |w| w.min(left));
    let start = pit::elapsed_100ns();
    loop {
        if ready() {
            return OK;
        }
        let past = pit::elapsed_100ns() - start;
        if past >= limit {
            break;
        }
        // Drivers use this for steps of a few microseconds as well.
        if limit - past > 20_000 { context::outside(|| context::pause(1)) } else { core::hint::spin_loop() }
    }
    if limit == left {
        set(op, operation::LATE, 1u8);
    }
    TIMEOUT
}
unsafe extern "win64" fn timed_delay(op: *mut u8, _mode: u8, _alert: u8, time: *const i64) -> u32 {
    let Some(time) = interval(time) else { return INVALID };
    match timed(op, Some(time), || false) {
        // A complete delay is the success here.
        TIMEOUT if field::<u8>(op, operation::LATE) == 0 => OK,
        status => status,
    }
}
unsafe extern "win64" fn timed_wait(
    op: *mut u8, object: *mut u8, _why: u32, _mode: u8, _alert: u8, limit: *const i64,
) -> u32 {
    if object.is_null() {
        return INVALID;
    }
    timed(op, interval(limit), || kernel::take(object))
}

// ---- reports ---------------------------------------------------------------------------------
/// anyOS keeps no reports. The driver gets no handle, and the log a line.
extern "win64" fn report(_: u64, code: u32, a: u64, b: u64, c: u64, d: u64) -> u64 {
    crate::serial_println!("NT display: driver reports {:#x} ({:#x} {:#x} {:#x} {:#x})", code, a, b, c, d);
    0
}

// ---- tables of the firmware --------------------------------------------------------------------
unsafe fn firmware(provider: u32, name: Option<u32>, room: u32, out: *mut u8, needed: *mut u32) -> u32 {
    let name = name.map(u32::to_le_bytes);
    let found = firmware::find(provider, name, |name| acpi_pm::table(&name, 0));
    let (status, bytes) = match &found {
        Ok(data) if data.len() > room as usize || out.is_null() => (firmware::TOO_SMALL, data.len()),
        Ok(data) => {
            out.copy_from_nonoverlapping(data.as_ptr(), data.len());
            (OK, data.len())
        }
        Err(status) => (*status, 0),
    };
    let asked = name.map(|n| alloc::format!("{}", n.escape_ascii()));
    crate::serial_println!("NT display: firmware table {:?} of {:#x}: {:#x}, {} bytes", asked, provider, status, bytes);
    if !needed.is_null() {
        needed.write(bytes as u32);
    }
    status
}
unsafe extern "win64" fn firmware_list(_: u64, provider: u32, room: u32, out: *mut u8, needed: *mut u32) -> u32 {
    firmware(provider, None, room, out, needed)
}
unsafe extern "win64" fn firmware_read(_: u64, provider: u32, name: u32, room: u32, out: *mut u8, needed: *mut u32) -> u32 {
    firmware(provider, Some(name), room, out, needed)
}

unsafe extern "win64" fn query(handle: u64, kind: u32, out: *mut u8) -> u32 {
    const REPORTS: u32 = 1;
    const TIMED: u32 = 2;
    const FIRMWARE: u32 = 5;
    if adapter::own(handle).is_none() || out.is_null() {
        return INVALID;
    }
    let functions: &[*const ()] = match kind {
        REPORTS => &[report as *const (), nothing as *const (), nothing as *const ()],
        TIMED => &[timed_start as *const (), timed_delay as *const (), timed_wait as *const ()],
        FIRMWARE => &[firmware_list as *const (), firmware_read as *const ()],
        _ => {
            crate::serial_println!("NT display: service {} is absent", kind);
            return UNSUPPORTED;
        }
    };
    if usize::from(field::<u16>(out, 0)) < 0x20 + functions.len() * 8 {
        return INVALID;
    }
    set(out, 0x08, handle);
    for (i, f) in [nothing as *const (), nothing as *const ()].iter().chain(functions).enumerate() {
        set(out, 0x10 + i * 8, *f as u64);
    }
    OK
}

// ---- other devices -------------------------------------------------------------------------------
/// `PCI_DEVICE_PRESENCE_PARAMETERS`
unsafe extern "win64" fn present(handle: u64, wish: *const u8, out: *mut u8) -> u32 {
    let Some(own) = adapter::own(handle) else { return INVALID };
    if wish.is_null() || out.is_null() || field::<u32>(wish, 0) < 0x18 {
        return INVALID;
    }
    let flags: u32 = field(wish, 4);
    let on = |bit: u32| flags & bit != 0;
    let word = |at: usize| field::<u16>(wish, at);
    let byte = |at: usize| field::<u8>(wish, at);
    let here = own.place();
    let found = pci::devices().iter().any(|d| {
        (!on(4) || (d.vendor_id, d.device_id) == (word(0x08), word(0x0a)))
            && (!on(2) || d.revision_id == byte(0x0c))
            && (!on(1) || d.subsystem == Some([word(0x0e), word(0x10)]))
            && (!on(8) || (d.class_code, d.subclass) == (byte(0x12), byte(0x13)))
            && (!on(0x10) || d.prog_if == byte(0x14))
            && (!on(0x20 | 0x40) || d.bus == here.0)
            && (!on(0x40) || d.device == here.1)
    });
    out.write(found.into());
    OK
}

// ---- power and features ------------------------------------------------------------------------------
/// Every part of the card stays on, so nothing has to be done for these.
extern "win64" fn power(handle: u64, _part: u32) -> u32 {
    if adapter::own(handle).is_some() { OK } else { INVALID }
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn power_request(
    _: u64, _code: *const u8, _: u64, _: u64, _: u64, _: u64, done: *mut u64,
) -> u32 {
    if !done.is_null() {
        done.write(0);
    }
    UNSUPPORTED
}
/// None of the optional features of Windows is offered.
unsafe extern "win64" fn feature(wish: *mut u8) -> u32 {
    if wish.is_null() {
        return INVALID;
    }
    set(wish, 0x0c, 0u8);
    OK
}
extern "win64" fn connector(handle: u64) -> u32 {
    let Some(a) = adapter::own(handle) else { return INVALID };
    a.changed.store(true, Ordering::Release);
    OK
}

// ---- memory in one piece ---------------------------------------------------------------------------------
unsafe extern "win64" fn piece_new(handle: u64, wish: *mut u8) -> u32 {
    if adapter::own(handle).is_none() || wish.is_null() {
        return INVALID;
    }
    let address = system::contiguous(field(wish, 0), field(wish, 8), field(wish, 0x10), field(wish, 0x18), field(wish, 0x20));
    set(wish, 0x28, address);
    set(wish, 0x30, address);
    if address == 0 { NO_MEMORY } else { OK }
}
unsafe extern "win64" fn piece_free(_: u64, wish: *const u8) -> u32 {
    if wish.is_null() {
        return INVALID;
    }
    system::contiguous_free(field(wish, 0), 0, 1);
    OK
}
unsafe extern "win64" fn pages_new(handle: u64, wish: *mut u8) -> u32 {
    let Some(run) = executive::find("MmAllocatePagesForMdlEx").filter(|_| !wish.is_null()) else { return INVALID };
    if adapter::own(handle).is_none() {
        return INVALID;
    }
    let get = |at: usize| field::<u64>(wish, at);
    let bytes = get(0x18);
    let list = call!(run, get(0), get(8), get(0x10), bytes, field::<u32>(wish, 0x20), field::<u32>(wish, 0x24)) as u64;
    set(wish, 0x28, list);
    set(wish, 0x30, list);
    if list == 0 { NO_MEMORY } else { OK }
}
unsafe extern "win64" fn pages_free(_: u64, wish: *const u8) -> u32 {
    let list = if wish.is_null() { 0 } else { field::<u64>(wish, 0) };
    let Some(run) = executive::find("MmFreePagesFromMdl").filter(|_| list != 0) else { return INVALID };
    call!(run, list);
    // As with the function of the kernel, the driver frees the list itself.
    OK
}

/// DxgkCbMapMdlToIoMmu: a card may use the pages of this list. anyOS does not translate the
/// addresses of a card, so it reaches them already, at the addresses in the list.
/// If it ever does (IOMMU), this has to map the pages and the other one to take them away.
unsafe extern "win64" fn map_for_card(handle: u64, wish: *mut u8) -> u32 {
    let list = if wish.is_null() { 0 } else { field::<u64>(wish, 0) };
    if list == 0 || adapter::own(handle).is_none() {
        return INVALID;
    }
    let Some(mark) = MARKS.lock().name(handle) else { return NO_MEMORY };
    set(wish, 8, mark);
    OK
}
unsafe extern "win64" fn unmap_for_card(handle: u64, wish: *const u8) {
    let mark = if wish.is_null() { 0 } else { field::<u64>(wish, 0) };
    if adapter::own(handle).is_none() || !MARKS.lock().give_back(handle, mark) {
        crate::serial_println!("NT display: a list that the card shall no longer use is not known");
    }
}
static MARKS: Spinlock<Marks> = Spinlock::new(Marks::new());
/// The driver of this card has ended.
pub(super) fn gone(handle: u64) {
    let left = MARKS.lock().end(handle);
    if left != 0 {
        crate::serial_println!("NT display: the driver has left {} lists that its card could use", left);
    }
}

/// DxgkCbLogEtwEvent: what a driver tells about its card, such as the details of an error
unsafe extern "win64" fn log_event(id: *const u8, kind: u8, bytes: u16, data: *const u8) {
    use core::sync::atomic::{AtomicU32, Ordering};
    const MOST: usize = 64;
    static TOLD: AtomicU32 = AtomicU32::new(0);
    if !super::super::trace::on() || id.is_null() || data.is_null() || TOLD.fetch_add(1, Ordering::Relaxed) >= 100 {
        return;
    }
    let name: [u32; 4] = core::array::from_fn(|i| field(id, i * 4));
    let mut words = [0u32; MOST];
    let count = (bytes as usize / 4).min(MOST);
    for (i, word) in words[..count].iter_mut().enumerate() {
        *word = field(data, i * 4);
    }
    crate::serial_println!("NT display: driver tells {:x?} kind {}, {} bytes: {:x?}", name, kind, bytes, &words[..count]);
}

pub(super) fn fill(place: impl Fn(usize, *const ())) {
    place(at::QUERY_SERVICES, query as *const ());
    place(at::IS_DEVICE_PRESENT, present as *const ());
    place(at::LOG_EVENT, log_event as *const ());
    for i in at::POWER {
        place(i, power as *const ());
    }
    place(at::POWER_REQUEST, power_request as *const ());
    for i in at::NOTICES {
        place(i, nothing as *const ());
    }
    place(at::OVERLAY_OFF, nothing as *const ());
    place(at::CONNECTOR_CHANGE, connector as *const ());
    place(at::NEW_PIECE, piece_new as *const ());
    place(at::FREE_PIECE, piece_free as *const ());
    place(at::NEW_PAGES, pages_new as *const ());
    place(at::FREE_PAGES, pages_free as *const ());
    place(at::MAP_FOR_CARD, map_for_card as *const ());
    place(at::UNMAP_FOR_CARD, unmap_for_card as *const ());
    place(at::IS_FEATURE_ENABLED, feature as *const ());
}
