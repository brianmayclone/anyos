// SPDX-License-Identifier: MIT
//! Functions that storage, input and Bluetooth drivers need beyond those of
//! network drivers. They complete the table in `library.rs`.
use super::{
    memory::BUILD,
    storport::{field, set},
};
use core::sync::atomic::AtomicU32;

pub(super) mod devices;
fn owner() -> Option<usize> {
    super::context::domain().map(|domain| core::ptr::from_ref(domain) as usize)
}

const INVALID: u32 = 0xc000_000d;
const RANGE: i32 = 34;

/// Not started in safe mode
static SAFE_MODE: AtomicU32 = AtomicU32::new(0);
/// Start of the addresses that belong to the system
static RANGE_START: u64 = 0xffff_8000_0000_0000;
/// The bus agrees with every request of the system.
unsafe extern "win64" fn forward(_device: u64, irp: *mut u8) -> u8 {
    set(irp, 0x30, 0u32);
    1
}

// ---- text ------------------------------------------------------------------------
fn lower(c: u16) -> u16 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}
unsafe fn compare(a: *const u16, b: *const u16, n: usize, map: fn(u16) -> u16) -> i32 {
    for i in 0..n {
        let (x, y) = (map(*a.add(i)), map(*b.add(i)));
        if x != y || x == 0 {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}
unsafe extern "win64" fn wcsicmp(a: *const u16, b: *const u16) -> i32 {
    compare(a, b, usize::MAX, lower)
}
unsafe extern "win64" fn wcsnicmp(a: *const u16, b: *const u16, n: usize) -> i32 {
    compare(a, b, n, lower)
}
unsafe extern "win64" fn wcsncmp(a: *const u16, b: *const u16, n: usize) -> i32 {
    compare(a, b, n, |c| c)
}
unsafe extern "win64" fn wcschr(mut p: *const u16, c: u16) -> *const u16 {
    loop {
        if *p == c {
            return p;
        }
        if *p == 0 {
            return core::ptr::null();
        }
        p = p.add(1);
    }
}
unsafe extern "win64" fn wcsncpy(out: *mut u16, from: *const u16, n: usize) -> *mut u16 {
    let mut ended = false;
    for i in 0..n {
        let c = if ended { 0 } else { *from.add(i) };
        ended |= c == 0;
        *out.add(i) = c;
    }
    out
}
unsafe fn append<T: Copy + PartialEq + Default>(
    out: *mut T, size: usize, from: *const T, count: usize,
) -> i32 {
    let end = T::default();
    let Some(used) = (0..size).find(|i| *out.add(*i) == end) else { return 22 };
    let mut n = 0;
    while n < count && *from.add(n) != end {
        if used + n + 1 >= size {
            if count != usize::MAX {
                *out = end;
                return RANGE;
            }
            // Cut on request
            break;
        }
        *out.add(used + n) = *from.add(n);
        n += 1;
    }
    *out.add(used + n) = end;
    0
}
unsafe extern "win64" fn strncat_s(out: *mut u8, size: usize, from: *const u8, n: usize) -> i32 {
    append(out, size, from, n)
}
unsafe extern "win64" fn wcscat_s(out: *mut u16, size: usize, from: *const u16) -> i32 {
    append(out, size, from, usize::MAX - 1)
}
unsafe extern "win64" fn itoa_s(value: i32, out: *mut u8, size: usize, base: u32) -> i32 {
    if out.is_null() || size == 0 || !(2..=36).contains(&base) {
        return 22;
    }
    let minus = value < 0 && base == 10;
    let mut rest = if minus { value.unsigned_abs() } else { value as u32 };
    let mut digits = [0u8; 33];
    let mut n = 0;
    loop {
        digits[n] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(rest % base) as usize];
        n += 1;
        rest /= base;
        if rest == 0 {
            break;
        }
    }
    if minus {
        digits[n] = b'-';
        n += 1;
    }
    if n >= size {
        *out = 0;
        return RANGE;
    }
    for i in 0..n {
        *out.add(i) = digits[n - 1 - i];
    }
    *out.add(n) = 0;
    0
}
type Order = unsafe extern "win64" fn(*const u8, *const u8) -> i32;
/// Heap sort: no extra memory, and no bad case for the order of the input
unsafe extern "win64" fn qsort(base: *mut u8, count: usize, width: usize, order: Order) {
    let at = |i: usize| base.add(i * width);
    let sink = |mut root: usize, end: usize| loop {
        let mut child = root * 2 + 1;
        if child >= end {
            return;
        }
        if child + 1 < end && order(at(child), at(child + 1)) < 0 {
            child += 1;
        }
        if order(at(root), at(child)) >= 0 {
            return;
        }
        core::ptr::swap_nonoverlapping(at(root), at(child), width);
        root = child;
    };
    if width == 0 {
        return;
    }
    for i in (0..count / 2).rev() {
        sink(i, count);
    }
    for end in (1..count).rev() {
        core::ptr::swap_nonoverlapping(at(0), at(end), width);
        sink(0, end);
    }
}

// ---- system ----------------------------------------------------------------------
/// NTDDI version: Windows 10 in the upper half, its update in the lower one
extern "win64" fn version_available(version: u32) -> u8 {
    let own = if BUILD >= 19041 { 0x0a00_0008 } else { 0x0a00_0000 };
    (version <= own).into()
}
unsafe extern "win64" fn active_processors(mask: *mut u64) -> u32 {
    if !mask.is_null() {
        mask.write(1);
    }
    1
}
/// No limit on the time of deferred calls
unsafe extern "win64" fn dpc_watchdog(out: *mut u8) -> u32 {
    out.write_bytes(0, 0x14);
    0
}
unsafe extern "win64" fn valid_address(address: u64) -> u8 {
    super::memory::physical(address).is_some().into()
}
extern "win64" fn zero() -> u64 {
    0
}
extern "win64" fn one() -> u64 {
    1
}
extern "win64" fn bad_handle() -> u32 {
    0xc000_0008
}
extern "win64" fn unsupported() -> u32 {
    0xc000_00bb
}
/// Normal priority
extern "win64" fn priority_hint() -> u32 {
    2
}
/// Native IRPs have no program requestor recorded. Do not substitute
/// the identity of a thread processing the IRP later.
extern "win64" fn system_process() -> u64 {
    4
}
const STACK: u64 = 0x48;
/// Note who wants to know when the driver below is done with a packet.
unsafe extern "win64" fn completion(
    _device: u64, irp: *mut u8, routine: u64, context: u64, ok: u8, error: u8, cancel: u8,
) -> u32 {
    if irp.is_null() {
        return INVALID;
    }
    let next = (field::<u64>(irp, 0xb8) - STACK) as *mut u8;
    set(next, 0x38, routine);
    set(next, 0x40, context);
    let when = u8::from(ok != 0) << 6 | u8::from(error != 0) << 7 | u8::from(cancel != 0) << 5;
    set(next, 3, when);
    0
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "MmSystemRangeStart" => &raw const RANGE_START as usize,
        "EtwWriteString" | "EtwActivityIdControl" => zero as *const () as usize,
        "IoForwardIrpSynchronously" => forward as *const () as usize,
        "InitSafeBootMode" => &raw const SAFE_MODE as usize,
        "_wcsicmp" => wcsicmp as *const () as usize,
        "_wcsnicmp" => wcsnicmp as *const () as usize,
        "wcsncmp" => wcsncmp as *const () as usize,
        "wcschr" => wcschr as *const () as usize,
        "wcsncpy" => wcsncpy as *const () as usize,
        "strncat_s" => strncat_s as *const () as usize,
        "wcscat_s" => wcscat_s as *const () as usize,
        "_itoa_s" => itoa_s as *const () as usize,
        "qsort" => qsort as *const () as usize,
        "RtlIsNtDdiVersionAvailable" => version_available as *const () as usize,
        "RtlIsServicePackVersionInstalled" => version_available as *const () as usize,
        "KeQueryActiveProcessorCount" => active_processors as *const () as usize,
        "KeQueryDpcWatchdogInformation" => dpc_watchdog as *const () as usize,
        "MmCopyMemory" => super::memory::copy_memory as *const () as usize,
        "MmIsAddressValid" => valid_address as *const () as usize,
        "IoSetCompletionRoutineEx" => completion as *const () as usize,
        "IoGetIoPriorityHint" => priority_hint as *const () as usize,
        "IoGetRequestorProcessId" => system_process as *const () as usize,
        "PsGetCurrentProcessId" => return super::executive::find(name),
        "KeQueryGroupAffinity" | "KeQueryActiveGroupCount" => one as *const () as usize,
        "IoGetDevicePropertyData" => devices::get_property as *const () as usize,
        "IoSetDevicePropertyData" => devices::set_property as *const () as usize,
        "ZwOpenEvent" => super::executive::events::open as *const () as usize,
        "ZwQueryKey" => bad_handle as *const () as usize,
        "ExSetFirmwareEnvironmentVariable" | "PoFxPowerOnCrashdumpDevice"
        | "PoFxRegisterCrashdumpDevice" => unsupported as *const () as usize,
        "IoInvalidateDeviceRelations" => super::wddm::relations::invalidate as *const () as usize,
        "IoRequestDeviceEject" => super::wddm::relations::eject as *const () as usize,
        // Nothing to do, or an event that never comes
        "IoRegisterBootDriverReinitialization"
        | "KeSetSystemAffinityThread"
        | "PoRegisterSystemState"
        | "PoUnregisterSystemState" => zero as *const () as usize,
        _ => return super::asked::find(name)
            .or_else(|| super::access::find(name))
            .or_else(|| super::registers::find(name)),
    };
    Some(f as u64)
}
