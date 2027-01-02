// SPDX-License-Identifier: MIT
//! Kernel functions around dispatcher objects, request packets, registry
//! text and parsing. They complete the table in `kernel.rs`.
pub(super) mod deferred;
use super::{
    callbacks, context, executive::events, system::later, wddm::stack, wmi,
    kernel::{self, object, take},
    memory,
    storport::{field, set},
    wdf::call,
};
use crate::{
    arch::x86::pad_host::DeviceMapping,
    drivers::pci::{self, PciDevice},
    sync::spinlock::Spinlock,
};
use alloc::vec::Vec;

const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;
const NOT_FOUND: u32 = 0xc000_0034;
const INVALID: u32 = 0xc000_000d;

// ---- events, semaphores, threads ------------------------------------------------
unsafe extern "win64" fn init_event(p: *mut u8, kind: u32, state: u8) {
    object(p, (kind & 1) as u8, 0x18, state.into());
}
unsafe extern "win64" fn set_event(p: *mut u8, _boost: i32, _wait: u8) -> i32 {
    let old = field::<i32>(p, 4);
    kernel::set_event(p);
    old
}
unsafe extern "win64" fn reset_event(p: *mut u8) -> i32 {
    let old = field::<i32>(p, 4);
    kernel::reset_event(p);
    old
}
unsafe extern "win64" fn init_semaphore(p: *mut u8, count: i32, limit: i32) {
    object(p, 5, 0x20, count);
    set(p, 0x18, limit);
}
unsafe extern "win64" fn release_semaphore(p: *mut u8, _boost: i32, add: i32, _wait: u8) -> i32 {
    let old = field::<i32>(p, 4);
    set(p, 4, old.saturating_add(add).min(field(p, 0x18)));
    old
}
unsafe extern "win64" fn wait_many(
    count: u32,
    objects: *const *mut u8,
    any: u32,
    _reason: u32,
    _mode: u8,
    _alertable: u8,
    limit: *const i64,
) -> u32 {
    let objects = core::slice::from_raw_parts(objects, count.min(64) as usize);
    let mut hit = 0;
    let ready = context::wait(kernel::limit(limit), || {
        if any != 0 {
            let found = objects.iter().position(|p| take(*p));
            hit = found.unwrap_or(0) as u32;
            return found.is_some();
        }
        // All at once, or none
        let all = objects.iter().all(|p| field::<i32>(*p, 4) > 0);
        if all {
            objects.iter().for_each(|p| {
                take(*p);
            });
        }
        all
    });
    if ready { hit } else { 0x102 }
}
extern "win64" fn delay(_mode: u8, _alertable: u8, interval: *const i64) -> u32 {
    let ms = unsafe { kernel::limit(interval) }.unwrap_or(0);
    context::outside(|| context::sleep(ms.clamp(1, u32::MAX.into()) as u32));
    0
}
unsafe extern "win64" fn version(major: *mut u32, minor: *mut u32, build: *mut u32, pack: *mut u8) -> u8 {
    for (out, v) in [(major, 10), (minor, 0), (build, memory::BUILD)] {
        if !out.is_null() {
            out.write(v);
        }
    }
    if !pack.is_null() {
        set(pack, 0, 0u16);
    }
    0 // not a checked build
}
extern "win64" fn zero() -> u64 {
    0
}
extern "win64" fn missing() -> u32 {
    NOT_FOUND
}
static CALLBACKS: Spinlock<callbacks::Table> = Spinlock::new(callbacks::Table::new());
fn owner() -> Option<usize> {
    context::domain().map(|d| core::ptr::from_ref(d) as usize)
}
unsafe extern "win64" fn callback(out: *mut u64, attributes: *const u8, create: u8, several: u8) -> u32 {
    out.write(0);
    let Some(owner) = owner().filter(|_| !attributes.is_null()) else { return INVALID };
    let name = unicode(field(attributes, 0x10));
    let found = CALLBACKS.lock().open(owner, &name, create != 0, several != 0);
    crate::serial_println!("NT driver: callback object {}, create {}: {}", name, create != 0, found.is_some());
    let Some(object) = found else { return NOT_FOUND };
    out.write(object);
    0
}
extern "win64" fn callback_register(object: u64, routine: u64, context: u64) -> u64 {
    owner().and_then(|o| CALLBACKS.lock().register(o, object, (routine, context))).unwrap_or(0)
}
extern "win64" fn callback_end(id: u64) {
    if let Some(owner) = owner() {
        CALLBACKS.lock().end(owner, id);
        // The driver may unload the code of the routine right after this.
        let thread = crate::task::scheduler::current_tid();
        context::wait(None, || !CALLBACKS.lock().busy(id, thread));
    }
}
unsafe extern "win64" fn callback_notify(object: u64, first: u64, second: u64) {
    // The routines may register others, so the list is free while they run.
    let all = owner().map(|o| CALLBACKS.lock().routines(o, object)).unwrap_or_default();
    let thread = crate::task::scheduler::current_tid();
    for id in all {
        let Some((routine, context)) = CALLBACKS.lock().begin(id, thread) else { continue };
        call!(routine, context, first, second);
        CALLBACKS.lock().done(id, thread);
    }
}

// ---- hardware ---------------------------------------------------------------------
static MAPS: Spinlock<Vec<DeviceMapping>> = Spinlock::new(Vec::new());
static LARGE: Spinlock<Vec<memory::Registers>> = Spinlock::new(Vec::new());
/// The window of the kernel has 16 MiB for all devices.
const SMALL: usize = 1 << 20;
/// MmWriteCombined. Everything else is not cached.
const COMBINED: u32 = 2;
/// The same for MmMapIoSpaceEx, whose third number is the protection
const PAGE_COMBINED: u32 = 0x400;
extern "win64" fn map_io_ex(address: u64, bytes: usize, protection: u32) -> u64 {
    map_io(address, bytes, if protection & PAGE_COMBINED != 0 { COMBINED } else { 0 })
}
pub(super) extern "win64" fn map_io(address: u64, bytes: usize, caching: u32) -> u64 {
    let page = address & !4095;
    let combine = caching == COMBINED;
    let end = bytes.checked_add((address - page) as usize).and_then(|end| end.checked_next_multiple_of(4096));
    let Some(span) = end else { return 0 };
    let base = if span <= SMALL && !combine {
        DeviceMapping::new(page, span).map(|map| {
            let base = map.base();
            MAPS.lock().push(map);
            base
        })
    } else {
        memory::Registers::new(page, span, combine).map(|map| {
            let base = map.base;
            LARGE.lock().push(map);
            base
        })
    };
    let Some(base) = base else {
        crate::serial_println!("NT driver: no mapping for {:#x} bytes of a device at {:#x}", bytes, address);
        return 0;
    };
    base + (address - page)
}
pub(super) extern "win64" fn unmap_io(address: u64, _bytes: usize) {
    MAPS.lock().retain(|m| m.base() != address & !4095);
    let gone = {
        let mut large = LARGE.lock();
        large.iter().position(|m| m.base == address & !4095).map(|i| large.swap_remove(i))
    };
    drop(gone);
}
pub(super) unsafe fn read_config(p: &PciDevice, at: u32, out: *mut u8, bytes: u32) -> u32 {
    let end = at.saturating_add(bytes).min(256);
    for i in at..end {
        out.add((i - at) as usize)
            .write(pci::pci_config_read8(p.bus, p.device, p.function, i as u8));
    }
    end.saturating_sub(at)
}
pub(super) unsafe fn write_config(p: &PciDevice, at: u32, from: *const u8, bytes: u32) -> u32 {
    let mut i = 0;
    while i < bytes && at + i < 256 {
        let left = (bytes - i).min(256 - at - i);
        // The widest access that fits, because some registers need it.
        let n = if (at + i) % 4 == 0 && left >= 4 {
            4
        } else if (at + i) % 2 == 0 && left >= 2 {
            2
        } else {
            1
        };
        let mut v = [0; 4];
        v[..n].copy_from_slice(core::slice::from_raw_parts(from.add(i as usize), n));
        let v = super::wddm::messages::written(p.bus, p.device, p.function, at + i, n as u32, u32::from_le_bytes(v));
        pci::config_access(p.bus, p.device, p.function, (at + i) as u8, n as u8, Some(v));
        i += n as u32;
    }
    i
}

// ---- request packets ------------------------------------------------------------------
const STACK: usize = 0x48;
/// One stack location for the bus driver, which answers in `call_driver`.
unsafe extern "win64" fn build_request(
    major: u32,
    device: u64,
    _buffer: u64,
    _length: u32,
    _offset: u64,
    event: u64,
    status: u64,
) -> *mut u8 {
    let p = memory::allocate(0xd0 + STACK);
    if !p.is_null() {
        set(p, 0x00, 6u16);
        set(p, 0x02, (0xd0 + STACK) as u16);
        set(p, 0x42, 1u8);
        set(p, 0x43, 2u8);
        set(p, 0x48, status);
        set(p, 0x50, event);
        set(p, 0xb8, p as u64 + 0xd0 + STACK as u64);
        set(p, 0xd0, major as u8);
        set(p, 0xd0 + 0x28, device);
    }
    p
}
unsafe extern "win64" fn call_driver(device: u64, irp: *mut u8) -> u32 {
    // `IoBuildDeviceIoControlRequest` has no packet to give, and MediaTek's drivers do not check.
    if irp.is_null() {
        return UNSUPPORTED;
    }
    let stack = (field::<u64>(irp, 0xb8) - STACK as u64) as *const u8;
    // Query of a bus interface
    let status = if field::<u16>(stack, 0) == 0x081b {
        let (size, version): (u16, u16) = (field(stack, 0x10), field(stack, 0x12));
        super::wdf::bus_interface(field(stack, 0x08), field(stack, 0x18), size, version)
    } else {
        UNSUPPORTED
    };
    let (block, event): (*mut u8, *mut u8) = (field(irp, 0x48), field(irp, 0x50));
    if !block.is_null() {
        set(block, 0, status);
    }
    if !event.is_null() {
        kernel::set_event(event);
    }
    if field::<u8>(irp, 0x47) == 0 {
        memory::free(irp);
        return status;
    }
    // A packet of the driver: it wants a call, and keeps the packet.
    set(irp, 0x30, status);
    let (run, argument): (u64, u64) = (field(stack, 0x38), field(stack, 0x40));
    call!(run, device, irp, argument);
    status
}
/// Packets of a driver are marked, others belong to `call_driver`.
unsafe extern "win64" fn allocate_request(stacks: u8, _charge: u8) -> *mut u8 {
    let bytes = 0xd0 + STACK * usize::from(stacks);
    let p = memory::allocate(bytes);
    if !p.is_null() {
        reset_request(p, stacks);
    }
    p
}
unsafe fn reset_request(p: *mut u8, stacks: u8) {
    let bytes = 0xd0 + STACK * usize::from(stacks);
    p.write_bytes(0, bytes);
    set(p, 0x00, 6u16);
    set(p, 0x02, bytes as u16);
    set(p, 0x42, stacks);
    set(p, 0x43, stacks + 1);
    set(p, 0x47, 1u8);
    set(p, 0xb8, p as u64 + bytes as u64);
}
unsafe extern "win64" fn reuse_request(p: *mut u8, status: u32) {
    reset_request(p, field(p, 0x42));
    set(p, 0x30, status);
}
unsafe extern "win64" fn free_request(p: *mut u8) {
    memory::free(p);
}
extern "win64" fn reference(object: u64) -> u64 {
    if let Some(count) = super::executive::events::adjust(object, true) { return count; }
    super::wddm::stack::reference(object).unwrap_or_else(|| super::wmi::reference(object))
}

unsafe extern "win64" fn delete_device(device: *mut u8) {
    super::system::notifications::forget(device as u64);
    if !super::wddm::stack::forget(device as u64) { return; }
    free_device(device);
}

unsafe fn free_device(device: *mut u8) {
    super::support::devices::forget(device as u64);
    memory::free(device);
}
pub(super) unsafe extern "win64" fn new_device(
    driver: u64, extra: u32, _name: u64, kind: u32, _: u32, _: u8, out: *mut u64,
) -> u32 {
    if out.is_null() { return INVALID; }
    let p = memory::allocate(0x150 + extra as usize);
    if p.is_null() {
        return NO_MEMORY;
    }
    set(p, 0x00, 3u16);
    set(p, 0x02, 0x150 + extra.min(0xfe00) as u16);
    set(p, 0x04, 1u32);
    set(p, 0x08, driver);
    set(p, 0x40, if extra != 0 { p as u64 + 0x150 } else { 0 });
    set(p, 0x48, kind);
    set(p, 0x4c, 1u8);
    if !super::wddm::stack::remember(p as u64) {
        memory::free(p);
        return NO_MEMORY;
    }
    out.write(p as u64);
    0
}
type Queue1 = unsafe extern "win64" fn(*mut u8, u64);
type Lock = unsafe extern "win64" fn(*mut u8, *mut u8);
type Unlock = unsafe extern "win64" fn(*mut u8, u8);
type Peek = unsafe extern "win64" fn(*mut u8, u64, u64) -> u64;
unsafe extern "win64" fn init_queue(
    q: *mut u8,
    insert: u64,
    remove: u64,
    peek: u64,
    lock: u64,
    unlock: u64,
    cancel: u64,
) -> u32 {
    set(q, 0, 1u32);
    for (i, f) in [insert, remove, peek, lock, unlock, cancel].into_iter().enumerate() {
        set(q, 8 + i * 8, f);
    }
    0
}
unsafe fn locked<T>(q: *mut u8, f: impl FnOnce() -> T) -> T {
    let mut level = 0u8;
    field::<Lock>(q, 0x20)(q, &mut level);
    let result = f();
    field::<Unlock>(q, 0x28)(q, level);
    result
}
unsafe extern "win64" fn queue_insert(q: *mut u8, irp: u64, _context: u64) {
    locked(q, || field::<Queue1>(q, 0x08)(q, irp));
}
unsafe extern "win64" fn queue_remove(q: *mut u8, wanted: u64) -> u64 {
    locked(q, || {
        let irp = field::<Peek>(q, 0x18)(q, 0, wanted);
        if irp != 0 {
            field::<Queue1>(q, 0x10)(q, irp);
        }
        irp
    })
}

// ---- files of the package ----------------------------------------------------------------
/// The whole file in memory. Drivers read firmware and tables this way.
unsafe extern "win64" fn open_file(
    status: *mut u32,
    handle: *mut u64,
    length: *mut u32,
    name: *const u8,
    _highest: u64,
) {
    let name = unicode(name);
    let plain = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':']);
    let data = plain.then(|| super::package_file(&name)).flatten();
    let copy = data.map(|d| {
        let p = memory::allocate(d.len());
        if !p.is_null() {
            p.copy_from_nonoverlapping(d.as_ptr(), d.len());
        }
        (p, d.len())
    });
    let Some((p, bytes)) = copy.filter(|(p, _)| !p.is_null()) else {
        crate::serial_println!("NT driver: file {} is not in its package", name);
        status.write(0xc001_001b); // NDIS_STATUS_FILE_NOT_FOUND
        return;
    };
    handle.write(p as u64);
    length.write(bytes as u32);
    status.write(0);
}
unsafe extern "win64" fn map_file(status: *mut u32, out: *mut u64, handle: u64) {
    out.write(handle);
    status.write(0);
}
unsafe extern "win64" fn close_file(handle: *mut u8) {
    memory::free(handle);
}
pub(super) fn find_file(name: &str) -> Option<u64> {
    let f = match name {
        "NdisOpenFile" => open_file as *const () as usize,
        "NdisMapFile" => map_file as *const () as usize,
        "NdisUnmapFile" => zero as *const () as usize,
        "NdisCloseFile" => close_file as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}

// ---- text --------------------------------------------------------------------------------
unsafe extern "win64" fn init_ansi(out: *mut u8, text: *const u8) {
    let mut n = 0;
    while !text.is_null() && n < 65_534 && *text.add(n) != 0 {
        n += 1;
    }
    set(out, 0, n as u16);
    set(out, 2, if text.is_null() { 0 } else { n as u16 + 1 });
    set(out, 8, text as u64);
}
unsafe extern "win64" fn ansi_to_unicode(out: *mut u8, from: *const u8, allocate: u8) -> u32 {
    let n = usize::from(field::<u16>(from, 0));
    let text = field::<*const u8>(from, 8);
    if n > 32_000 {
        return 0xc000_00f0;
    }
    if allocate != 0 {
        let p = memory::allocate(n * 2 + 2);
        if p.is_null() {
            return NO_MEMORY;
        }
        set(out, 2, n as u16 * 2 + 2);
        set(out, 8, p as u64);
    } else if usize::from(field::<u16>(out, 2)) < n * 2 {
        return 0x8000_0005;
    }
    set(out, 0, n as u16 * 2);
    let target = field::<*mut u8>(out, 8);
    for i in 0..n {
        set(target, i * 2, u16::from(*text.add(i)));
    }
    if usize::from(field::<u16>(out, 2)) >= n * 2 + 2 {
        set(target, n * 2, 0u16);
    }
    0
}
unsafe extern "win64" fn free_unicode(p: *mut u8) {
    memory::free(field(p, 8));
    p.write_bytes(0, 16);
}
/// Counted UTF-16 text, with other characters than ASCII as `?`
pub(super) unsafe fn unicode(p: *const u8) -> alloc::string::String {
    if p.is_null() {
        return Default::default();
    }
    let n = usize::from(field::<u16>(p, 0)) / 2;
    let text = field::<*const u16>(p, 8);
    (0..n)
        .map(|i| text.add(i).read_unaligned())
        .map(|c| if c < 128 { c as u8 as char } else { '?' })
        .collect()
}
unsafe extern "win64" fn guid_from_text(text: *const u8, out: *mut u8) -> u32 {
    let text = unicode(text);
    let mut digits = text.bytes().filter_map(|c| (c as char).to_digit(16));
    let mut raw = [0u8; 16];
    if text.len() != 38 || !text.starts_with('{') || !text.ends_with('}') {
        return INVALID;
    }
    for b in &mut raw {
        let (Some(high), Some(low)) = (digits.next(), digits.next()) else { return INVALID };
        *b = (high << 4 | low) as u8;
    }
    // The first three numbers are stored with the low byte first.
    raw[..4].reverse();
    raw[4..6].reverse();
    raw[6..8].reverse();
    out.copy_from_nonoverlapping(raw.as_ptr(), 16);
    0
}
unsafe extern "win64" fn guid_to_text(guid: *const u8, out: *mut u8) -> u32 {
    let b = |i: usize| *guid.add(i);
    let text = alloc::format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        field::<u32>(guid, 0), field::<u16>(guid, 4), field::<u16>(guid, 6),
        b(8), b(9), b(10), b(11), b(12), b(13), b(14), b(15)
    );
    let mut ansi = [0u64; 2];
    let p = ansi.as_mut_ptr().cast::<u8>();
    set(p, 0, text.len() as u16);
    set(p, 8, text.as_ptr() as u64);
    ansi_to_unicode(out, p, 1)
}
unsafe extern "win64" fn strchr(mut p: *const u8, c: i32) -> *const u8 {
    loop {
        if *p == c as u8 {
            return p;
        }
        if *p == 0 {
            return core::ptr::null();
        }
        p = p.add(1);
    }
}
unsafe extern "win64" fn memchr(p: *const u8, c: i32, n: usize) -> *const u8 {
    (0..n).find(|i| *p.add(*i) == c as u8).map_or(core::ptr::null(), |i| p.add(i))
}
unsafe extern "win64" fn strncpy(out: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    let mut ended = false;
    for i in 0..n {
        let c = if ended { 0 } else { *from.add(i) };
        ended |= c == 0;
        out.add(i).write(c);
    }
    out
}
/// Numbers, words and characters. `%s` and `%c` are followed by their size.
unsafe fn scan(mut text: *const u8, mut f: *const u8, args: &[u64]) -> i32 {
    let mut args = args.iter().copied();
    let mut found = 0;
    let skip = |p: &mut *const u8| {
        while (**p).is_ascii_whitespace() {
            *p = p.add(1);
        }
    };
    while *f != 0 {
        if (*f).is_ascii_whitespace() {
            skip(&mut text);
            f = f.add(1);
            continue;
        }
        if *f != b'%' {
            if *text != *f {
                break;
            }
            (text, f) = (text.add(1), f.add(1));
            continue;
        }
        f = f.add(1);
        let ignore = *f == b'*';
        if ignore {
            f = f.add(1);
        }
        let mut width = 0usize;
        while (*f).is_ascii_digit() {
            width = width * 10 + usize::from(*f - b'0');
            f = f.add(1);
        }
        let width = if width == 0 { usize::MAX } else { width };
        let mut bytes = 4;
        loop {
            match *f {
                b'h' => bytes /= 2,
                b'l' if *f.add(1) == b'l' => {
                    bytes = 8;
                    f = f.add(1);
                }
                b'I' if *f.add(1) == b'6' => {
                    bytes = 8;
                    f = f.add(2);
                }
                b'l' => {}
                _ => break,
            }
            f = f.add(1);
        }
        let kind = *f;
        f = f.add(1);
        if kind != b'c' {
            skip(&mut text);
        }
        if *text == 0 {
            return if found == 0 { -1 } else { found };
        }
        let mut target = || if ignore { Some(0) } else { args.next() };
        match kind {
            b'd' | b'u' | b'i' | b'x' | b'X' => {
                let mut used = 0;
                let minus = *text == b'-';
                if minus || *text == b'+' {
                    (text, used) = (text.add(1), 1);
                }
                let hex = *text == b'0' && *text.add(1) | 32 == b'x';
                let base = if matches!(kind, b'x' | b'X') || kind == b'i' && hex { 16 } else { 10 };
                if hex && base == 16 {
                    (text, used) = (text.add(2), used + 2);
                }
                let (mut v, mut digits) = (0u64, 0);
                while used < width {
                    let Some(d) = (*text as char).to_digit(base) else { break };
                    v = v.wrapping_mul(base.into()).wrapping_add(d.into());
                    (text, used, digits) = (text.add(1), used + 1, digits + 1);
                }
                if digits == 0 {
                    break;
                }
                let v = if minus { v.wrapping_neg() } else { v };
                let Some(out) = target() else { break };
                if !ignore {
                    let v = v.to_le_bytes();
                    (out as *mut u8).copy_from_nonoverlapping(v.as_ptr(), bytes);
                    found += 1;
                }
            }
            b's' | b'c' => {
                let limit = match (kind, width) {
                    (b'c', usize::MAX) => 1,
                    (_, width) => width,
                };
                let mut n = 0;
                while n < limit && *text.add(n) != 0 {
                    if kind == b's' && (*text.add(n)).is_ascii_whitespace() {
                        break;
                    }
                    n += 1;
                }
                let Some(out) = target() else { break };
                if !ignore {
                    let room = args.next().unwrap_or(0) as u32 as usize;
                    if n + usize::from(kind == b's') > room {
                        break;
                    }
                    (out as *mut u8).copy_from_nonoverlapping(text, n);
                    if kind == b's' {
                        (out as *mut u8).add(n).write(0);
                    }
                    found += 1;
                }
                text = text.add(n);
            }
            b'%' if *text == b'%' => text = text.add(1),
            _ => break,
        }
    }
    found
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn sscanf_s(
    text: *const u8, f: *const u8,
    a: u64, b: u64, c: u64, d: u64, e: u64, g: u64, h: u64, i: u64,
    j: u64, k: u64, l: u64, m: u64, n: u64, o: u64, p: u64, q: u64,
) -> i32 {
    scan(text, f, &[a, b, c, d, e, g, h, i, j, k, l, m, n, o, p, q])
}

core::arch::global_asm!(
    // Checks the stack size in RAX, which has to survive. Driver threads run
    // on stacks that are mapped as a whole.
    ".global nt_check_stack",
    "nt_check_stack: ret",
);
extern "C" {
    fn nt_check_stack();
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "PsGetVersion" => version as *const () as usize,
        "KeInitializeEvent" => init_event as *const () as usize,
        "KeSetEvent" => set_event as *const () as usize,
        "KeClearEvent" | "KeResetEvent" => reset_event as *const () as usize,
        "KeInitializeSemaphore" => init_semaphore as *const () as usize,
        "KeReleaseSemaphore" => release_semaphore as *const () as usize,
        "KeWaitForMultipleObjects" => wait_many as *const () as usize,
        "KeDelayExecutionThread" => delay as *const () as usize,
        "KeSetPriorityThread"
        | "PoSetSystemState" => zero as *const () as usize,
        "ObReferenceObjectByHandle" => super::executive::handles::reference as *const () as usize,
        "ExCreateCallback" => callback as *const () as usize,
        "ExRegisterCallback" => callback_register as *const () as usize,
        "ExUnregisterCallback" => callback_end as *const () as usize,
        "ExNotifyCallback" => callback_notify as *const () as usize,
        "RtlRaiseException" => super::seh::raise_exception as *const () as usize,
        "__C_specific_handler" => super::seh::handler as *const () as usize,
        "__chkstk" => nt_check_stack as *const () as usize,
        "MmMapIoSpace" => map_io as *const () as usize,
        "MmMapIoSpaceEx" => map_io_ex as *const () as usize,
        "MmUnmapIoSpace" => unmap_io as *const () as usize,
        "IoGetAttachedDeviceReference" | "IoGetAttachedDevice" => attached as *const () as usize,
        "IoBuildSynchronousFsdRequest" => build_request as *const () as usize,
        "IoAllocateIrp" => allocate_request as *const () as usize,
        "IoReuseIrp" => reuse_request as *const () as usize,
        "IoDeleteDevice" => delete_device as *const () as usize,
        "IoFreeIrp" => free_request as *const () as usize,
        "IoCreateDevice" => new_device as *const () as usize,
        "IoAttachDeviceToDeviceStack" => super::wddm::stack::attach as *const () as usize,
        "IoDetachDevice" => super::wddm::stack::detach as *const () as usize,
        "PoCallDriver" => call_driver as *const () as usize,
        "IofCallDriver" => call_driver as *const () as usize,
        "IoCsqInitialize" => init_queue as *const () as usize,
        "IoCsqInsertIrp" => queue_insert as *const () as usize,
        "IoCsqRemoveNextIrp" => queue_remove as *const () as usize,
        "IoWMIOpenBlock" => super::wmi::open as *const () as usize,
        "IoWMIQueryAllData" => super::wmi::query as *const () as usize,
        "ObfReferenceObject" => reference as *const () as usize,
        "ObDereferenceObjectDeferDelete" => deferred::defer as *const () as usize,
        "ObfDereferenceObject" => deferred::direct as *const () as usize,
        "ZwOpenKey" | "ZwQueryValueKey" => missing as *const () as usize,
        "RtlInitAnsiString" | "RtlInitString" => init_ansi as *const () as usize,
        "RtlAnsiStringToUnicodeString" => ansi_to_unicode as *const () as usize,
        "RtlFreeUnicodeString" => free_unicode as *const () as usize,
        "RtlGUIDFromString" => guid_from_text as *const () as usize,
        "RtlStringFromGUID" => guid_to_text as *const () as usize,
        "strchr" => strchr as *const () as usize,
        "memchr" => memchr as *const () as usize,
        "strncpy" => strncpy as *const () as usize,
        "sscanf_s" => sscanf_s as *const () as usize,
        _ => return super::system::find(name),
    };
    Some(f as u64)
}
/// There is one device object per device, so it is the top of its stack.
extern "win64" fn attached(device: u64) -> u64 {
    device
}
