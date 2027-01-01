// SPDX-License-Identifier: MIT
//! Kernel functions that the driver of AMD imports beyond those of other makers:
//! push locks, rundown protection, the end of a few lists of names. What would
//! reach files, programs or the power of the computer is refused.
use super::super::{
    context, executive, kernel, memory, objects,
    storport::{field, set},
    wdf::call,
};

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
/// Mark of a list that names registers and no memory (MDL_IO_SPACE)
pub(in crate::drivers::nt) const REGISTERS: u16 = 0x0800;
const NOT_FOUND: u32 = 0xc000_0034;

extern "win64" fn zero() -> u64 {
    0
}
extern "win64" fn unsupported() -> u32 {
    UNSUPPORTED
}
extern "win64" fn not_found() -> u32 {
    NOT_FOUND
}

// ---- EX_PUSH_LOCK: opaque, zero is free. Here 1 is exclusive, 2 for each that shares it.
// One thread of a driver runs at a time, so plain reads and writes are enough.
unsafe extern "win64" fn clear(p: *mut u64) {
    p.write(0);
}
unsafe extern "win64" fn lock_exclusive(p: *mut u64, _flags: u32) {
    context::wait(None, || p.read() == 0);
    p.write(1);
}
unsafe extern "win64" fn lock_shared(p: *mut u64, _flags: u32) {
    context::wait(None, || p.read() & 1 == 0);
    p.write(p.read() + 2);
}
unsafe extern "win64" fn unlock_exclusive(p: *mut u64, _flags: u32) {
    if p.read() != 1 {
        context::abandon("driver releases a push lock that it does not have");
    }
    p.write(0);
}
unsafe extern "win64" fn unlock_shared(p: *mut u64, _flags: u32) {
    if p.read() < 2 || p.read() & 1 != 0 {
        context::abandon("driver releases a push lock that it does not share");
    }
    p.write(p.read() - 2);
}

// ---- EX_RUNDOWN_REF: 1 once the end has begun, 2 for each user -------------------------
unsafe extern "win64" fn rundown_enter(p: *mut u64) -> u8 {
    let open = p.read() & 1 == 0;
    if open {
        p.write(p.read() + 2);
    }
    open.into()
}
unsafe extern "win64" fn rundown_leave(p: *mut u64) {
    if p.read() < 2 {
        context::abandon("driver ends a protection that it does not have");
    }
    p.write(p.read() - 2);
}
unsafe extern "win64" fn rundown_wait(p: *mut u64) {
    p.write(p.read() | 1);
    context::wait(None, || p.read() == 1);
}
unsafe extern "win64" fn rundown_done(p: *mut u64) {
    p.write(1);
}

// ---- names, processes, memory ----------------------------------------------------------
/// The first name of a path, and what comes after its backslash
unsafe extern "win64" fn dissect(path: *const u8, first: *mut u8, rest: *mut u8) {
    let units = usize::from(field::<u16>(path, 0)) / 2;
    let text: *const u16 = field(path, 8);
    let (from, end, next) = super::super::rtl::first_name(core::slice::from_raw_parts(
        if units == 0 { core::ptr::NonNull::dangling().as_ptr() } else { text },
        units,
    ));
    for (out, from, to) in [(first, from, end), (rest, next, units)] {
        let bytes = (to - from) as u16 * 2;
        set(out, 0, [bytes, bytes]);
        set(out, 8, if bytes == 0 { 0 } else { text.add(from) as u64 });
    }
}
/// The address of the only process that a driver sees
fn first_process() -> usize {
    static FIRST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let own = super::super::wdm::find("IoGetCurrentProcess").map_or(0, |f| unsafe { call!(f, 0u64) });
    FIRST.store(own, core::sync::atomic::Ordering::Relaxed);
    FIRST.as_ptr() as usize
}
/// Cached pages without a flag. The driver gets fewer if there are not as many.
unsafe extern "win64" fn pages(lowest: u64, highest: u64, skip: u64, bytes: usize) -> u64 {
    executive::find("MmAllocatePagesForMdlEx").map_or(0, |f| call!(f, lowest, highest, skip, bytes, 1u32, 0u32))
}
/// A list for registers of the card, see `registerlist.rs`
unsafe extern "win64" fn registers(entries: *const [u64; 2], count: usize, out: *mut u64) -> u32 {
    const INVALID: u32 = 0xc000_000d;
    const FULL: u32 = 0xc000_009a;
    if entries.is_null() || out.is_null() || count > 4096 {
        return INVALID;
    }
    out.write(0);
    let Some(card) = super::adapter::current() else { return UNSUPPORTED };
    let (start, bytes) = match super::registerlist::whole(core::slice::from_raw_parts(entries, count), &card.memory()) {
        Ok(all) => all,
        Err(status) => return status,
    };
    let pages = bytes as usize / 4096;
    let list = memory::allocate(0x30 + pages * 8);
    let address = if list.is_null() { 0 } else { objects::map_io(start, bytes as usize, 0) };
    if address == 0 {
        memory::free(list);
        return FULL;
    }
    set(list, 0x08, (0x30 + pages.min(4096) * 8) as u16);
    set(list, 0x0a, REGISTERS | 3); // locked and mapped
    set(list, 0x18, address);
    set(list, 0x20, address);
    set(list, 0x28, bytes);
    for i in 0..pages {
        set(list, 0x30 + i * 8, (start >> 12) + i as u64);
    }
    out.write(list as u64);
    OK
}
/// SECURITY_SUBJECT_CONTEXT of the system: no client, only the token of the process
unsafe extern "win64" fn subject(out: *mut u8) {
    set(out, 0, [0u64, 0, executive::token(), 0]);
}
/// Only numbers. A format with text would need another size for each of them.
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn scan_wide(
    text: *const u16, format: *const u16, a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64,
) -> i32 {
    let (mut narrow, mut wish) = ([0u8; 512], [0u8; 128]);
    for (from, to) in [(text, &mut narrow[..]), (format, &mut wish[..])] {
        for i in 0..to.len() - 1 {
            match from.add(i).read_unaligned() {
                0 => break,
                unit => to[i] = u8::try_from(unit).unwrap_or(b'?'),
            }
        }
    }
    if super::super::rtl::scans_text(&wish) {
        return -1;
    }
    kernel::find("sscanf_s").map_or(-1, |s| call!(s, narrow.as_ptr(), wish.as_ptr(), a, b, c, d, e, f, g, h) as i32)
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "ExInitializePushLock" | "ExInitializeRundownProtection" | "ExReInitializeRundownProtection" => {
            clear as *const () as usize
        }
        "ExAcquirePushLockExclusiveEx" => lock_exclusive as *const () as usize,
        "ExAcquirePushLockSharedEx" => lock_shared as *const () as usize,
        "ExReleasePushLockExclusiveEx" => unlock_exclusive as *const () as usize,
        "ExReleasePushLockSharedEx" => unlock_shared as *const () as usize,
        "ExAcquireRundownProtection" => rundown_enter as *const () as usize,
        "ExReleaseRundownProtection" => rundown_leave as *const () as usize,
        "ExWaitForRundownProtectionRelease" => rundown_wait as *const () as usize,
        "ExRundownCompleted" => rundown_done as *const () as usize,
        "FsRtlDissectName" => dissect as *const () as usize,
        "PsInitialSystemProcess" => first_process(),
        "IoDriverObjectType" => return executive::find("IoDeviceObjectType"),
        "MmAllocateMdlForIoSpace" => registers as *const () as usize,
        "MmAllocatePagesForMdl" => pages as *const () as usize,
        "SeCaptureSubjectContext" => subject as *const () as usize,
        "swscanf_s" => scan_wide as *const () as usize,
        "KeAreAllApcsDisabled" => super::threads::apcs_disabled as *const () as usize,
        // One processor, no recorder, a security context without references, no time of creation.
        "KeRevertToUserAffinityThreadEx"
        | "PsGetProcessCreateTimeQuadPart"
        | "SeLockSubjectContext"
        | "SeUnlockSubjectContext"
        | "SeReleaseSubjectContext"
        | "WmiTraceMessageVa" => zero as *const () as usize,
        "ObReferenceObjectByName" => not_found as *const () as usize,
        "IoGetDeviceDirectory"
        | "ZwDeleteFile"
        | "ZwInitiatePowerAction"
        | "ZwQueryDirectoryFile"
        | "ZwQueryObject"
        | "ZwTerminateProcess" => unsupported as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
