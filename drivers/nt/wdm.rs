// SPDX-License-Identifier: MIT
//! Drivers of the oldest model (WDM) for USB devices. The driver puts its own
//! device object on the one of the bus. Request packets (IRP) walk down that
//! stack, and their completion routines run on the way back.
use super::{
    context::{self, Context},
    kernel, memory,
    objects::unicode,
    storport::{field, set},
    usb::{self, Engine},
    wdf::{self, call, host, Host},
    wdfusb,
};
use alloc::{string::String, vec::Vec};

const STACK: usize = 0x48;
const HEAD: usize = 0xd0;
const OK: u32 = 0;
const PENDING: u32 = 0x103;
const MORE: u32 = 0xc000_0016; // STATUS_MORE_PROCESSING_REQUIRED
const UNSUPPORTED: u32 = 0xc000_00bb;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const SMALL: u32 = 0xc000_0023;
const PNP: u8 = 0x1b;
const POWER: u8 = 0x16;
const INTERNAL: u8 = 0x0f;
const DISPATCH: u8 = 2;

/// Part of the state of a driver
#[derive(Default)]
pub(super) struct State {
    driver: u64,
    /// Device object of the bus, and the topmost one
    bus: u64,
    /// Packets from above with their number
    upper: Vec<(u64, u64)>,
    /// Packets that `IoBuild...Request` made, freed at their end
    built: Vec<u64>,
    /// Packets at the bus
    below: Vec<u64>,
    /// Packets at the bus whose sender waits, with status and length
    waited: Vec<(u64, Option<(u32, usize)>)>,
    /// KTIMER, time and KDPC
    timers: Vec<(u64, u64, u64, u32)>,
}
fn state() -> &'static mut State {
    &mut host().state().wdm
}
fn bus() -> &'static Engine {
    let engine = host().state().usb.engine;
    engine.unwrap_or_else(|| context::abandon("USB call from a driver of another bus"))
}

// ---- packets -------------------------------------------------------------------------------
unsafe fn initialize(p: *mut u8, stacks: u8) {
    let bytes = HEAD + STACK * usize::from(stacks);
    p.write_bytes(0, bytes);
    set(p, 0x00, 6u16);
    set(p, 0x02, bytes as u16);
    set(p, 0x42, stacks);
    set(p, 0x43, stacks + 1);
    set(p, 0xb8, p as u64 + bytes as u64);
}
/// A packet for the topmost device, whose first location is filled in next.
unsafe fn packet(device: u64, major: u8, minor: u8) -> Option<(*mut u8, *mut u8)> {
    let stacks = field::<u8>(device as *const u8, 0x4c).max(1);
    let p = memory::allocate(HEAD + STACK * usize::from(stacks));
    if p.is_null() {
        return None;
    }
    initialize(p, stacks);
    set(p, 0x30, UNSUPPORTED);
    let next = p.add(HEAD + STACK * usize::from(stacks - 1));
    set(next, 0, major);
    set(next, 1, minor);
    Some((p, next))
}
unsafe extern "win64" fn initialize_packet(p: *mut u8, _bytes: u16, stacks: i8) {
    initialize(p, stacks as u8);
}
unsafe extern "win64" fn call_driver(device: u64, irp: *mut u8) -> u32 {
    let at: u8 = field(irp, 0x43);
    if at <= 1 {
        context::abandon("driver sent a packet without a free stack location");
    }
    let location = (field::<u64>(irp, 0xb8) - STACK as u64) as *mut u8;
    set(irp, 0x43, at - 1);
    set(irp, 0xb8, location as u64);
    set(location, 0x28, device);
    let major = usize::from(field::<u8>(location, 0)).min(PNP.into());
    let driver: *const u8 = field(device as *const u8, 8);
    if driver.is_null() {
        return at_bus(irp, location);
    }
    let run: u64 = field(driver, 0x70 + 8 * major);
    call!(run, device, irp as u64) as u32
}
/// Requests of the driver to the device below it
unsafe fn at_bus(irp: *mut u8, location: *mut u8) -> u32 {
    let (major, minor): (u8, u8) = (field(location, 0), field(location, 1));
    let status = match major {
        INTERNAL => {
            let code: u32 = field(location, 0x18);
            let urb: *mut u8 = field(location, 0x08);
            match code {
                0x22_0003 if !urb.is_null() => match usb::parse(bus(), urb, irp as u64) {
                    // A driver may use the device while a new configuration
                    // comes back, and wait for it. That needs a level where
                    // waiting is allowed, so the sender finishes this one.
                    Some(op) if context::irql() == 0 && field::<u16>(urb, 2) <= 1 => {
                        let id = irp as u64;
                        state().waited.push((id, None));
                        bus().submit(op);
                        let mut end = None;
                        context::wait(None, || {
                            let all = &mut state().waited;
                            let i = all.iter().position(|w| w.0 == id && w.1.is_some());
                            end = i.and_then(|i| all.swap_remove(i).1);
                            end.is_some()
                        });
                        let (status, len) = end.unwrap_or((UNSUPPORTED, 0));
                        usb::finish(urb, status, len);
                        status
                    }
                    Some(op) => {
                        set(location, 3, field::<u8>(location, 3) | 1);
                        state().below.push(irp as u64);
                        bus().submit(op);
                        return PENDING;
                    }
                    None => {
                        usb::finish(urb, UNSUPPORTED, 0);
                        UNSUPPORTED
                    }
                },
                0x22_0013 if !urb.is_null() => {
                    urb.cast::<u32>().write(3); // connected and enabled
                    OK
                }
                0x22_0007 => OK,
                _ => UNSUPPORTED,
            }
        }
        // Start, removal and stop succeed, questions stay unanswered.
        PNP if minor <= 6 || minor == 0x17 => OK,
        PNP => field(irp, 0x30),
        POWER => OK,
        _ => UNSUPPORTED,
    };
    set(irp, 0x30, status);
    complete(irp, 0);
    status
}
/// The device below is done. Completion routines run from the lowest one up.
unsafe extern "win64" fn complete(irp: *mut u8, _boost: i8) {
    let count: u8 = field(irp, 0x42);
    loop {
        let at: u8 = field(irp, 0x43);
        if at > count {
            break;
        }
        let location = field::<u64>(irp, 0xb8) as *mut u8;
        set(irp, 0x43, at + 1);
        set(irp, 0xb8, location as u64 + STACK as u64);
        let control: u8 = field(location, 3);
        set(irp, 0x41, control & 1);
        let status: u32 = field(irp, 0x30);
        let cancelled = field::<u8>(irp, 0x44) != 0;
        let wanted = (status as i32 >= 0 && control & 0x40 != 0)
            || ((status as i32) < 0 && control & 0x80 != 0)
            || (cancelled && control & 0x20 != 0);
        let (run, argument): (u64, u64) = (field(location, 0x38), field(location, 0x40));
        if wanted && run != 0 {
            // The routine gets the device that set it, none for a sender
            // without a location of its own.
            let device = if at + 1 > count { 0 } else { field(location, STACK + 0x28) };
            if call!(run, device, irp as u64, argument) as u32 == MORE {
                return;
            }
        } else if control & 1 != 0 && at < count {
            let above = location.add(STACK);
            set(above, 3, field::<u8>(above, 3) | 1);
        }
    }
    ended(irp);
}
/// Nobody above: tell the sender.
unsafe fn ended(irp: *mut u8) {
    let s = state();
    if let Some(i) = s.upper.iter().position(|(p, _)| *p == irp as u64) {
        let (_, id) = s.upper.swap_remove(i);
        bus().answer(id, field(irp, 0x30));
        return memory::free(irp);
    }
    let (block, event): (*mut u8, *mut u8) = (field(irp, 0x48), field(irp, 0x50));
    if !block.is_null() {
        set(block, 0, field::<u32>(irp, 0x30));
        set(block, 8, field::<u64>(irp, 0x38));
    }
    if !event.is_null() {
        kernel::set_event(event);
    }
    if let Some(i) = s.built.iter().position(|p| *p == irp as u64) {
        s.built.swap_remove(i);
        memory::free(irp);
    }
}
/// A transfer is over. Runs on the service thread.
pub(super) unsafe fn done(context: &Context, id: u64, status: u32, len: usize) {
    let s = state();
    if let Some(w) = s.waited.iter_mut().find(|w| w.0 == id) {
        w.1 = Some((status, len));
        return;
    }
    let Some(i) = s.below.iter().position(|p| *p == id) else { return };
    s.below.swap_remove(i);
    let irp = id as *mut u8;
    let location = field::<u64>(irp, 0xb8) as *const u8;
    usb::finish(field(location, 0x08), status, len);
    set(irp, 0x30, status);
    context.at(DISPATCH, || complete(irp, 0));
}
unsafe extern "win64" fn cancel(irp: *mut u8) -> u8 {
    set(irp, 0x44, 1u8);
    let routine: u64 = field(irp, 0x68);
    if routine != 0 {
        set(irp, 0x68, 0u64);
        // The routine gives the lock back that is taken for it.
        set(irp, 0x45, context::raise(DISPATCH));
        let location = field::<u64>(irp, 0xb8) as *const u8;
        let device = if field::<u8>(irp, 0x43) <= field(irp, 0x42) { field(location, 0x28) } else { 0 };
        call!(routine, device, irp as u64);
        return 1;
    }
    if state().below.contains(&(irp as u64)) {
        bus().cancel(irp as u64);
        return 1;
    }
    0
}
unsafe extern "win64" fn cancel_lock(level: *mut u8) {
    level.write(context::raise(DISPATCH));
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn build_control(
    code: u32, device: u64, input: u64, input_len: u32, output: u64, output_len: u32, internal: u8,
    event: u64, block: u64,
) -> *mut u8 {
    let major = if internal != 0 { INTERNAL } else { 0x0e };
    let Some((irp, next)) = packet(device, major, 0) else { return core::ptr::null_mut() };
    set(next, 0x08, output_len);
    set(next, 0x10, input_len);
    set(next, 0x18, code);
    set(irp, 0x18, if input != 0 { input } else { output });
    set(irp, 0x70, output);
    set(irp, 0x48, block);
    set(irp, 0x50, event);
    state().built.push(irp as u64);
    irp
}
unsafe extern "win64" fn build_plain(
    major: u32, device: u64, _buffer: u64, _length: u32, _offset: u64, event: u64, block: u64,
) -> *mut u8 {
    let Some((irp, _)) = packet(device, major as u8, 0) else { return core::ptr::null_mut() };
    set(irp, 0x48, block);
    set(irp, 0x50, event);
    state().built.push(irp as u64);
    irp
}
unsafe extern "win64" fn free_packet(irp: *mut u8) {
    state().built.retain(|p| *p != irp as u64);
    memory::free(irp);
}

// ---- devices ------------------------------------------------------------------------------------
unsafe fn top(mut device: u64) -> u64 {
    loop {
        match field::<u64>(device as *const u8, 0x18) {
            0 => return device,
            above => device = above,
        }
    }
}
unsafe extern "win64" fn attach(source: u64, target: u64) -> u64 {
    let below = top(target);
    set(below as *mut u8, 0x18, source);
    set(source as *mut u8, 0x4c, field::<u8>(below as *const u8, 0x4c) + 1);
    // The object has no field for the one below. It is in the reserved part.
    set(source as *mut u8, 0x140, below);
    below
}
unsafe extern "win64" fn detach(below: u64) {
    set(below as *mut u8, 0x18, 0u64);
}
unsafe extern "win64" fn topmost(device: u64) -> u64 {
    top(device)
}
unsafe extern "win64" fn lower(device: u64) -> u64 {
    field(device as *const u8, 0x140)
}
unsafe extern "win64" fn property(_device: u64, kind: u32, room: u32, out: *mut u8, used: *mut u32) -> u32 {
    wdfusb::device_property(kind, room, out, used)
}
/// Every device stays switched on, so a request for power is done at once.
unsafe extern "win64" fn request_power(
    device: u64, minor: u8, power: u32, routine: u64, argument: u64, out: *mut u64,
) -> u32 {
    if !out.is_null() {
        out.write(0);
    }
    let mut block = [0u64; 2];
    call!(routine, device, minor, power, argument, block.as_mut_ptr() as u64);
    PENDING
}
extern "win64" fn power_state() -> u32 {
    1 // D0 before
}

// ---- locks against removal ---------------------------------------------------------------------------
unsafe extern "win64" fn guard_new(p: *mut u8) {
    set(p, 0, 0u8);
    set(p, 4, 1i32);
}
unsafe extern "win64" fn guard_take(p: *mut u8) -> u32 {
    if field::<u8>(p, 0) != 0 {
        return 0xc000_0056; // STATUS_DELETE_PENDING
    }
    set(p, 4, field::<i32>(p, 4) + 1);
    OK
}
unsafe extern "win64" fn guard_drop(p: *mut u8) {
    set(p, 4, field::<i32>(p, 4) - 1);
}
unsafe extern "win64" fn guard_end(p: *mut u8) {
    set(p, 0, 1u8);
    set(p, 4, field::<i32>(p, 4) - 2);
}

// ---- timers -------------------------------------------------------------------------------------------
unsafe extern "win64" fn timer_new(p: *mut u8) {
    timer_new_kind(p, 0);
}
unsafe extern "win64" fn timer_new_kind(p: *mut u8, kind: u32) {
    p.write_bytes(0, 0x40);
    set(p, 0, 8 + (kind & 1) as u8);
}
unsafe extern "win64" fn timer_set(p: *mut u8, due: i64, dpc: u64) -> u8 {
    timer_set_period(p, due, 0, dpc)
}
unsafe extern "win64" fn timer_set_period(p: *mut u8, due: i64, period: u32, dpc: u64) -> u8 {
    let was = timer_cancel(p);
    set(p, 4, 0i32);
    let ms = if due < 0 { due.unsigned_abs().div_ceil(10_000) } else { 1 };
    state().timers.push((p as u64, wdf::now_ms() + ms.max(1), dpc, period));
    host().domain.line.wake();
    was
}
unsafe extern "win64" fn timer_cancel(p: *mut u8) -> u8 {
    let timers = &mut state().timers;
    let before = timers.len();
    timers.retain(|t| t.0 != p as u64);
    (timers.len() < before).into()
}
pub(super) unsafe fn run_timers(h: &'static Host) -> bool {
    let now = wdf::now_ms();
    let timers = &mut h.state().wdm.timers;
    let Some(i) = timers.iter().position(|t| t.1 <= now) else { return false };
    let (timer, _, dpc, period) = timers[i];
    if period != 0 {
        timers[i].1 = now + u64::from(period);
    } else {
        timers.swap_remove(i);
    }
    kernel::set_event(timer as *mut u8);
    if dpc != 0 {
        context::defer(dpc as usize, 0, 0);
    }
    true
}

// ---- settings --------------------------------------------------------------------------------------------
/// Every key shows the settings of the package.
pub(super) const KEY: u64 = 0x5e77_1000;
unsafe extern "win64" fn open_device_key(_device: u64, _kind: u32, _access: u32, out: *mut u64) -> u32 {
    out.write(KEY);
    OK
}
unsafe extern "win64" fn open_driver_key(
    _driver: u64, _kind: u32, _access: u32, _flags: u32, out: *mut u64,
) -> u32 {
    out.write(KEY);
    OK
}
unsafe extern "win64" fn open_key(out: *mut u64, _access: u32, _attributes: u64) -> u32 {
    out.write(KEY);
    OK
}
unsafe extern "win64" fn query_value(
    _key: u64, name: *const u8, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    let name = unicode(name);
    let values = &*host().values.get();
    let Some((_, text)) = values.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)) else {
        return NOT_FOUND;
    };
    show_value(&name, text, class, out, room, used)
}
/// One setting in the form that `ZwQueryValueKey` gives
pub(super) unsafe fn show_value(
    name: &str, text: &str, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    let (kind, data) = wdf::setting(text);
    // Full information has the name as well, partial information only data.
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let head = match class {
        1 => (20 + units.len()).next_multiple_of(8),
        2 => 12,
        _ => return INVALID,
    };
    let all = head + data.len();
    used.write(all as u32);
    if (room as usize) < all {
        return SMALL;
    }
    out.write_bytes(0, head);
    set(out, 4, kind);
    if class == 1 {
        set(out, 8, head as u32);
        set(out, 12, data.len() as u32);
        set(out, 16, units.len() as u32);
        out.add(20).copy_from_nonoverlapping(units.as_ptr(), units.len());
    } else {
        set(out, 8, data.len() as u32);
    }
    out.add(head).copy_from_nonoverlapping(data.as_ptr(), data.len());
    OK
}

unsafe fn wide_len(p: *const u16) -> usize {
    (0..1024).find(|i| p.add(*i).read_unaligned() == 0).unwrap_or(1024)
}
/// Several settings at once, into variables or through a routine
unsafe extern "win64" fn query_values(
    _relative: u32, _path: u64, mut entry: *const u8, context: u64, _environment: u64,
) -> u32 {
    const TOP: u32 = 3; // changes the key only
    const REQUIRED: u32 = 4;
    const DIRECT: u32 = 0x20;
    let values = &*host().values.get();
    loop {
        let (routine, name): (u64, *const u16) = (field(entry, 0), field(entry, 0x10));
        let (flags, target): (u32, u64) = (field(entry, 8), field(entry, 0x18));
        if routine == 0 && name.is_null() {
            return OK;
        }
        let (default_kind, default, default_len): (u32, *const u8, u32) =
            (field(entry, 0x20), field(entry, 0x28), field(entry, 0x30));
        entry = entry.add(0x38);
        if name.is_null() || flags & TOP != 0 {
            continue;
        }
        let units = core::slice::from_raw_parts(name, wide_len(name));
        let wanted = String::from_utf16_lossy(units);
        let known = values.iter().find(|(k, _)| k.eq_ignore_ascii_case(&wanted));
        let default_kind = default_kind & 0xff_ffff;
        let (kind, data) = match known {
            Some((_, text)) => wdf::setting(text),
            None if default_kind != 0 && !default.is_null() => {
                let len = match (default_len, default_kind) {
                    (0, 1 | 2) => (wide_len(default.cast()) + 1) * 2,
                    (0, 4) => 4,
                    (len, _) => len as usize,
                };
                (default_kind, core::slice::from_raw_parts(default, len).to_vec())
            }
            None if flags & REQUIRED != 0 => return NOT_FOUND,
            None => continue,
        };
        if flags & DIRECT == 0 {
            if routine != 0 {
                let status = call!(routine, name as u64, kind, data.as_ptr() as u64, data.len() as u32, context, target);
                if (status as i32) < 0 {
                    return status as u32;
                }
            }
            continue;
        }
        let out = target as *mut u8;
        if matches!(kind, 1 | 2) {
            // A counted text, whose memory the caller may leave to us
            let mut room = usize::from(field::<u16>(out, 2));
            if field::<u64>(out, 8) == 0 {
                let p = memory::allocate(data.len());
                if p.is_null() {
                    return 0xc000_009a;
                }
                room = data.len();
                set(out, 2, room as u16);
                set(out, 8, p as u64);
            }
            let len = data.len().min(room);
            field::<*mut u8>(out, 8).copy_from_nonoverlapping(data.as_ptr(), len);
            set(out, 0, len.saturating_sub(2) as u16);
        } else if data.len() <= 4 {
            out.copy_from_nonoverlapping(data.as_ptr(), data.len());
        } else {
            // A negative number at the target is the size of its memory.
            let room = field::<i32>(out, 0);
            if room < 0 && data.len() <= room.unsigned_abs() as usize {
                out.copy_from_nonoverlapping(data.as_ptr(), data.len());
            } else {
                return SMALL;
            }
        }
    }
}

// ---- small things -------------------------------------------------------------------------------------------
extern "win64" fn zero() -> u64 {
    0
}
extern "win64" fn one() -> u64 {
    1
}
extern "win64" fn normal_priority() -> u32 {
    8
}
extern "win64" fn unsupported() -> u32 {
    UNSUPPORTED
}
unsafe extern "win64" fn refuse(device: u64, irp: *mut u8) -> u32 {
    let _ = device;
    set(irp, 0x30, NOT_FOUND);
    complete(irp, 0);
    NOT_FOUND
}
static PROCESS: [u8; 16] = *b"System\0\0\0\0\0\0\0\0\0\0";
extern "win64" fn process() -> u64 {
    PROCESS.as_ptr() as u64
}
static FILES: u64 = 0;
unsafe extern "win64" fn named_event(_name: u64, handle: *mut u64) -> *mut u8 {
    let p = memory::allocate(0x18);
    if !p.is_null() {
        kernel::init_event(p);
        kernel::set_event(p);
        handle.write(p as u64);
    }
    p
}
unsafe extern "win64" fn semaphore_state(p: *const u8) -> i32 {
    field(p, 4)
}
/// Year, month, day, hour, minute, second and millisecond to 100 ns since 1601
unsafe extern "win64" fn time_from_fields(fields: *const [i16; 8], out: *mut i64) -> u8 {
    let [y, m, d, h, min, s, ms, _] = fields.read_unaligned().map(i64::from);
    if !(1601..=30827).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return 0;
    }
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 584_694;
    out.write(((((days * 24 + h) * 60 + min) * 60 + s) * 1000 + ms) * 10_000);
    1
}
unsafe extern "win64" fn utf8(out: *mut u8, room: u32, used: *mut u32, from: *const u16, bytes: u32) -> u32 {
    let units = core::slice::from_raw_parts(from, bytes as usize / 2);
    let text = String::from_utf16_lossy(units);
    if !used.is_null() {
        used.write(text.len() as u32);
    }
    if out.is_null() {
        return OK;
    }
    let n = text.len().min(room as usize);
    out.copy_from_nonoverlapping(text.as_ptr(), n);
    if n < text.len() { SMALL } else { OK }
}

// ---- descriptors (usbd.sys) ------------------------------------------------------------------------------------
unsafe extern "win64" fn find_descriptor(
    buffer: *const u8, total: u32, start: *const u8, kind: i32,
) -> *const u8 {
    let end = buffer.add(total as usize);
    let mut at = start;
    while at.add(2) <= end && *at != 0 {
        if i32::from(*at.add(1)) == kind {
            return at;
        }
        at = at.add((*at).into());
    }
    core::ptr::null()
}
unsafe extern "win64" fn find_interface(
    config: *const u8, start: *const u8, number: i32, alternate: i32, class: i32, subclass: i32,
    protocol: i32,
) -> *const u8 {
    let total = u32::from(field::<u16>(config, 2));
    let mut at = start;
    loop {
        at = find_descriptor(config, total, at, 4);
        if at.is_null() {
            return at;
        }
        let fits = |i: usize, wanted: i32| wanted == -1 || i32::from(*at.add(i)) == wanted;
        if fits(2, number) && fits(3, alternate) && fits(5, class) && fits(6, subclass) && fits(7, protocol) {
            return at;
        }
        at = at.add((*at).into());
    }
}
/// A request that selects the configuration, with room for all pipes. The list
/// holds pairs of an interface descriptor and the address of its part.
unsafe extern "win64" fn new_selection(config: u64, list: *mut [u64; 2]) -> *mut u8 {
    let mut count = 0;
    let mut bytes = 0x28;
    while (*list.add(count))[0] != 0 && count < 32 {
        bytes += 0x18 + 0x18 * usize::from(*((*list.add(count))[0] as *const u8).add(4));
        count += 1;
    }
    let urb = memory::allocate(bytes.max(0x88));
    if urb.is_null() {
        return urb;
    }
    urb.write_bytes(0, bytes.max(0x88));
    set(urb, 0, bytes as u16);
    set(urb, 0x18, config);
    let mut at = 0x28;
    for i in 0..count {
        let from = (*list.add(i))[0] as *const u8;
        let pipes = *from.add(4);
        let part = urb.add(at);
        let own = 0x18 + 0x18 * usize::from(pipes);
        set(part, 0, own as u16);
        set(part, 2, *from.add(2));
        set(part, 3, *from.add(3));
        set(part, 0x10, u32::from(pipes));
        for p in 0..usize::from(pipes) {
            set(part, 0x18 + 0x18 * p + 0x10, 4096u32);
        }
        (*list.add(i))[1] = part as u64;
        at += own;
    }
    urb
}
pub(super) fn find_usb(name: &str) -> Option<u64> {
    let f = match name {
        "USBD_ParseDescriptors" => find_descriptor as *const () as usize,
        "USBD_ParseConfigurationDescriptorEx" => find_interface as *const () as usize,
        "USBD_CreateConfigurationRequestEx" => new_selection as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
/// Reports of input devices: no radio sends them to its driver here.
pub(super) fn find_reports(name: &str) -> Option<u64> {
    name.starts_with("HidP_").then_some(unsupported as *const () as usize as u64)
}
pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "IofCallDriver" | "PoCallDriver" => call_driver as *const () as usize,
        "IofCompleteRequest" => complete as *const () as usize,
        "IoCancelIrp" => cancel as *const () as usize,
        "IoAcquireCancelSpinLock" => cancel_lock as *const () as usize,
        "IoInitializeIrp" => initialize_packet as *const () as usize,
        "IoBuildDeviceIoControlRequest" => build_control as *const () as usize,
        "IoBuildSynchronousFsdRequest" => build_plain as *const () as usize,
        "IoFreeIrp" => free_packet as *const () as usize,
        "IoAttachDeviceToDeviceStack" => attach as *const () as usize,
        "IoDetachDevice" => detach as *const () as usize,
        "IoGetAttachedDevice" | "IoGetAttachedDeviceReference" => topmost as *const () as usize,
        "IoGetLowerDeviceObject" => lower as *const () as usize,
        "IoGetDeviceProperty" => property as *const () as usize,
        "PoRequestPowerIrp" => request_power as *const () as usize,
        "PoSetPowerState" => power_state as *const () as usize,
        "IoInitializeRemoveLockEx" => guard_new as *const () as usize,
        "IoAcquireRemoveLockEx" => guard_take as *const () as usize,
        "IoReleaseRemoveLockEx" => guard_drop as *const () as usize,
        "IoReleaseRemoveLockAndWaitEx" => guard_end as *const () as usize,
        "KeInitializeTimer" => timer_new as *const () as usize,
        "KeInitializeTimerEx" => timer_new_kind as *const () as usize,
        "KeSetTimer" => timer_set as *const () as usize,
        "KeSetTimerEx" => timer_set_period as *const () as usize,
        "KeCancelTimer" => timer_cancel as *const () as usize,
        "IoOpenDeviceRegistryKey" => open_device_key as *const () as usize,
        "IoOpenDriverRegistryKey" => open_driver_key as *const () as usize,
        "ZwOpenKey" => open_key as *const () as usize,
        "ZwQueryValueKey" => query_value as *const () as usize,
        "RtlQueryRegistryValues" | "RtlQueryRegistryValuesEx" => query_values as *const () as usize,
        "IoCreateNotificationEvent" => named_event as *const () as usize,
        "KeReadStateSemaphore" => semaphore_state as *const () as usize,
        "KeQueryPriorityThread" => normal_priority as *const () as usize,
        "PsIsSystemThread" => one as *const () as usize,
        "PsGetProcessImageFileName" | "IoGetCurrentProcess" => process as *const () as usize,
        "RtlTimeFieldsToTime" => time_from_fields as *const () as usize,
        "RtlUnicodeToUTF8N" => utf8 as *const () as usize,
        "IoFileObjectType" => &raw const FILES as usize,
        "ZwNotifyChangeKey" => unsupported as *const () as usize,
        "IoCreateSymbolicLink"
        | "IoDeleteSymbolicLink"
        | "IoGetRelatedDeviceObject"
        | "IoIs32bitProcess"
        | "KeEnterCriticalRegion"
        | "KeLeaveCriticalRegion"
        | "RtlWriteRegistryValue"
        | "ZwDeleteKey"
        | "ZwFlushBuffersFile" => zero as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}

// ---- life of a driver ----------------------------------------------------------------------------------------------
/// Every kind of request that the driver leaves out ends here.
pub(super) unsafe fn prepare(driver: *mut u8) {
    for i in 0..28 {
        set(driver, 0x70 + 8 * i, refuse as *const () as usize);
    }
}
/// Requests of the Bluetooth stack on their way to the topmost device
unsafe extern "win64" fn present(_: u64, _: u64) {
    let e = bus();
    loop {
        while let Some((id, urb)) = { let job = e.jobs.lock().pop_front(); job } {
            let above = top(state().bus);
            let Some((irp, next)) = packet(above, INTERNAL, 0) else {
                e.answer(id, 0xc000_009a);
                continue;
            };
            set(next, 0x08, urb);
            set(next, 0x18, 0x22_0003u32);
            state().upper.push((irp as u64, id));
            call_driver(above, irp);
        }
        context::outside(|| context::pause(1));
    }
}
/// Send a request of the system and wait for its end.
unsafe fn system_request(major: u8, minor: u8, what: &str) -> Result<(), String> {
    let above = top(state().bus);
    let (irp, next) = packet(above, major, minor).ok_or("not enough memory")?;
    if major == POWER {
        set(next, 0x10, 1u32); // state of the device: D0
        set(next, 0x18, 1u32);
    }
    let id = usb::number();
    state().upper.push((irp as u64, id));
    call_driver(above, irp);
    let mut status = None;
    context::wait(Some(60_000), || {
        status = bus().result(id);
        status.is_some()
    });
    match status {
        Some(s) if (s as i32) >= 0 => Ok(()),
        Some(s) => Err(alloc::format!("{} failed with {:#x}", what, s)),
        None => Err(alloc::format!("{} does not end", what)),
    }
}
/// Add the device after DriverEntry and start it. Runs inside the gate.
pub(super) unsafe fn start(h: &'static Host, driver: *mut u8) -> Result<(), String> {
    h.state().usb.engine = Some(usb::attach(&h.device, h.domain).ok_or("device is gone")?);
    h.state().usb.packets = true;
    let s = &mut h.state().wdm;
    s.driver = driver as u64;
    let device = wdf::device_object(0).ok_or("not enough memory")?;
    s.bus = device;
    wdf::serve_with(h)?;
    let extension: *const u8 = field(driver, 0x30);
    let add: u64 = field(extension, 8);
    if add == 0 {
        return Err("driver takes no devices".into());
    }
    let status = call!(add, driver as u64, device) as u32;
    if (status as i32) < 0 {
        return Err(alloc::format!("adding the device failed with {:#x}", status));
    }
    if top(device) == device {
        return Err("driver created no device".into());
    }
    system_request(PNP, 0, "starting the device")?;
    system_request(POWER, 2, "powering up")?;
    if kernel::spawn(present as *const () as u64, 0, 0) { Ok(()) } else { Err("no thread for requests".into()) }
}
