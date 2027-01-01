// SPDX-License-Identifier: MIT
//! Functions that drivers look up by name while they run (`MmGetSystemRoutineAddress`), and
//! a few that only older drivers import. `tests/drivers/nt/asked.rs` runs them on the host.
use super::{
    images, memory, objects,
    storport::{field, set},
    system,
};
use alloc::{string::String, vec::Vec};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NO_DEVICE: u32 = 0xc000_000e;
const TOO_SMALL: u32 = 0xc000_0023;
const NO_MEMORY: u32 = 0xc000_009a;
const UNSUPPORTED: u32 = 0xc000_00bb;
const TOO_LONG: u32 = 0xc000_00f0; // STATUS_INVALID_PARAMETER_2
const CUT: u32 = 0x8000_0005; // STATUS_BUFFER_OVERFLOW
const BAD: i32 = 22; // EINVAL
const RANGE: i32 = 34; // ERANGE
const REPLACED: u32 = 0x107; // STATUS_SOME_NOT_MAPPED

/// `RtlUTF8StringToUnicodeString`. What is no UTF-8 becomes U+FFFD, and the status tells so.
unsafe extern "win64" fn utf8_to_unicode(out: *mut u8, from: *const u8, allocate: u8) -> u32 {
    let (n, text) = (usize::from(field::<u16>(from, 0)), field::<*const u8>(from, 8));
    let bytes = if n == 0 { &[][..] } else { core::slice::from_raw_parts(text, n) };
    let whole = core::str::from_utf8(bytes).is_ok();
    let wide: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
    let used = wide.len() * 2;
    if used + 2 > usize::from(u16::MAX) {
        return TOO_LONG;
    }
    if allocate != 0 {
        let p = memory::allocate(used + 2);
        if p.is_null() {
            return NO_MEMORY;
        }
        set(out, 2, used as u16 + 2);
        set(out, 8, p as u64);
    }
    let room = usize::from(field::<u16>(out, 2));
    if room < used {
        return CUT;
    }
    let target = field::<*mut u8>(out, 8);
    target.copy_from_nonoverlapping(wide.as_ptr().cast(), used);
    if room >= used + 2 {
        set(target, used, 0u16);
    }
    set(out, 0, used as u16);
    if whole { OK } else { REPLACED }
}

/// `ExGetFirmwareType`: 1 for a BIOS, 2 for UEFI
extern "win64" fn firmware_type() -> u32 {
    u32::from(crate::boot_mode()) + 1
}

/// `RtlQueryModuleInformation`, which the WDK describes as `AuxKlibQueryModuleInformation`:
/// the drivers in memory, as an array of AUX_MODULE_BASIC_INFO or AUX_MODULE_EXTENDED_INFO.
/// The kernel is no Windows image and is not listed.
unsafe extern "win64" fn modules(length: *mut u32, each: u32, out: *mut u8) -> u32 {
    const BASIC: u32 = 8;
    const EXTENDED: u32 = 272;
    const PATH: usize = 256;
    const FOLDER: &str = "\\SystemRoot\\System32\\drivers\\";
    if length.is_null() || !matches!(each, BASIC | EXTENDED) {
        return INVALID;
    }
    let all = memory::images();
    let (room, need) = (length.read_unaligned(), all.len() as u32 * each);
    length.write_unaligned(need);
    if out.is_null() {
        return OK;
    }
    if room < need {
        return TOO_SMALL;
    }
    out.write_bytes(0, need as usize);
    for (i, (from, to)) in all.into_iter().enumerate() {
        let entry = out.add(i * each as usize);
        set(entry, 0, from);
        if each == EXTENDED {
            let path = alloc::format!("{}{}.sys", FOLDER, images::name(from).as_deref().unwrap_or("driver"));
            set(entry, 8, (to - from) as u32);
            set(entry, 12, FOLDER.len() as u16);
            // The last byte stays zero.
            let n = path.len().min(PATH - 1);
            entry.add(14).copy_from_nonoverlapping(path.as_ptr(), n);
        }
    }
    OK
}

/// `CcCoherencyFlushAndPurgeCache`. Files of drivers have no cache of their own here, so
/// their lists of sections are empty and nothing is left to write. Any other list is not
/// from anyOS, and the caller must not believe that its data is on the disk.
unsafe extern "win64" fn flush_file(sections: *const u64, _offset: *const i64, _length: u32, status: *mut u64, _flags: u32) {
    // Data, shared map, image
    let empty = sections.is_null() || (0..3).all(|i| sections.add(i).read_unaligned() == 0);
    if !status.is_null() {
        status.write_unaligned(if empty { OK } else { UNSUPPORTED }.into());
        status.add(1).write_unaligned(0);
    }
}

/// `IoAttachDeviceToDeviceStackSafe`: the same as the older function, with a status
unsafe extern "win64" fn attach(source: u64, target: u64, out: *mut u64) -> u32 {
    let Some(f) = objects::find("IoAttachDeviceToDeviceStack") else { return UNSUPPORTED };
    let f: unsafe extern "win64" fn(u64, u64) -> u64 = core::mem::transmute(f);
    let below = if target == 0 { 0 } else { f(source, target) };
    out.write(below);
    if below == 0 { NO_DEVICE } else { OK }
}

/// `MmIsDriverVerifying`: there is no verifier that could watch a driver.
extern "win64" fn not_verified() -> u32 {
    0
}
/// `PsGetProcessExitStatus`. The one process that drivers get never ends.
extern "win64" fn still_runs() -> u32 {
    0x103 // STATUS_PENDING
}

/// `PsGetCurrentThreadTeb`: all code of drivers runs on threads of the system, and those
/// have no block in a program.
extern "win64" fn no_program() -> u64 {
    0
}

unsafe extern "win64" fn strcat(out: *mut u8, from: *const u8) -> *mut u8 {
    let end = (0..).find(|i| *out.add(*i) == 0).unwrap_or(0);
    for i in 0.. {
        let c = *from.add(i);
        *out.add(end + i) = c;
        if c == 0 {
            break;
        }
    }
    out
}

unsafe extern "win64" fn wcscmp(a: *const u16, b: *const u16) -> i32 {
    for i in 0.. {
        let (x, y) = (*a.add(i), *b.add(i));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            break;
        }
    }
    0
}
/// Letters as in the locale "C", the only one in the kernel
unsafe extern "win64" fn wcslwr_s(text: *mut u16, room: usize) -> i32 {
    if text.is_null() {
        return BAD;
    }
    let Some(n) = (0..room).find(|i| *text.add(*i) == 0) else {
        if room > 0 {
            *text = 0;
        }
        return BAD;
    };
    for i in 0..n {
        let c = *text.add(i);
        *text.add(i) = if (65..=90).contains(&c) { c + 32 } else { c };
    }
    0
}
unsafe extern "win64" fn ultow_s(value: u32, out: *mut u16, room: usize, base: i32) -> i32 {
    if out.is_null() || room == 0 {
        return BAD;
    }
    *out = 0;
    if !(2..=36).contains(&base) {
        return BAD;
    }
    let (mut digits, mut n, mut rest) = ([0u16; 32], 0, value);
    while n == 0 || rest != 0 {
        digits[n] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(rest % base as u32) as usize].into();
        rest /= base as u32;
        n += 1;
    }
    if n >= room {
        return RANGE;
    }
    (0..n).for_each(|i| *out.add(i) = digits[n - 1 - i]);
    *out.add(n) = 0;
    0
}
/// `RtlxAnsiStringToUnicodeSize`, with the zero at the end. One byte is one character here.
unsafe extern "win64" fn unicode_size(text: *const u8) -> u32 {
    u32::from(field::<u16>(text, 0)) * 2 + 2
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "CcCoherencyFlushAndPurgeCache" => flush_file as *const () as usize,
        "ExGetFirmwareType" => firmware_type as *const () as usize,
        "IoAttachDeviceToDeviceStackSafe" => attach as *const () as usize,
        "MmIsDriverVerifying" => not_verified as *const () as usize,
        // Callers in the kernel get the same from both names.
        "NtQuerySystemInformation" => return system::find("ZwQuerySystemInformation"),
        "PsGetCurrentThreadTeb" => no_program as *const () as usize,
        "PsGetProcessExitStatus" => still_runs as *const () as usize,
        "RtlInitUTF8String" => return objects::find("RtlInitAnsiString"),
        "RtlQueryModuleInformation" => modules as *const () as usize,
        "RtlUTF8StringToUnicodeString" => utf8_to_unicode as *const () as usize,
        "RtlxAnsiStringToUnicodeSize" => unicode_size as *const () as usize,
        "_ultow_s" => ultow_s as *const () as usize,
        "_wcslwr_s" => wcslwr_s as *const () as usize,
        "strcat" => strcat as *const () as usize,
        "wcscmp" => wcscmp as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
