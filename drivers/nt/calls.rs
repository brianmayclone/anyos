// SPDX-License-Identifier: MIT
//! The functions of Windows that a driver calls, one line each, for a driver
//! that does not start and does not say why. `trace=6` in `driver.conf` turns
//! this on.
//!
//! Every imported function gets a small entry of its own that names it and
//! goes on to the real one with all arguments in place. The kernel does not use
//! the floating point registers, so they need no care.
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

const ENTRIES: usize = 1024;
/// A driver that works calls thousands of times a second.
const LINES: u32 = 16000;

struct Import {
    name: String,
    target: u64,
    /// Only counted
    quiet: bool,
}
/// Calls of each function since `busiest` was asked last
static COUNTS: [AtomicU32; ENTRIES] = [const { AtomicU32::new(0) }; ENTRIES];

/// What the driver calls most, for one that polls and never comes to an end
pub(super) fn busiest() -> String {
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for (i, count) in COUNTS.iter().enumerate() {
        counts.push((count.swap(0, Ordering::Relaxed), i));
    }
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let list = IMPORTS.lock();
    let mut text = String::new();
    for (count, i) in counts.iter().take(8).filter(|c| c.0 != 0) {
        let name = list.get(*i).map_or("?", |import| import.name.as_str());
        text.push_str(&alloc::format!(" {} {}", name, count));
    }
    text
}
/// Where a driver calls from while it goes round in a circle: function and caller, with how
/// often. Only while `counts_places`.
const PLACES: usize = 256;
static PLACE: [(AtomicU64, AtomicU32); PLACES] = [const { (AtomicU64::new(0), AtomicU32::new(0)) }; PLACES];
static COUNTING: AtomicBool = AtomicBool::new(false);

fn place(number: u32, caller: u64) {
    // An image lies in the last 2 GiB below its end, so 48 bits name every caller.
    let key = u64::from(number) << 48 | caller & 0xffff_ffff_ffff;
    let first = (key ^ key >> 9 ^ key >> 48).wrapping_mul(31) as usize;
    for i in 0..8 {
        let (name, count) = &PLACE[(first + i) % PLACES];
        let free = name.compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed);
        if free.is_ok() || free == Err(key) {
            count.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
}
/// Nothing without `trace=6`
pub(super) fn counts_places() {
    COUNTING.store(ON.load(Ordering::Relaxed), Ordering::Release);
}
/// The places since then, the busiest first
pub(super) fn tell_places() {
    if !COUNTING.swap(false, Ordering::AcqRel) {
        return;
    }
    let mut all: Vec<(u32, u64)> = PLACE.iter().map(|(key, n)| (n.swap(0, Ordering::Relaxed), key.swap(0, Ordering::Relaxed))).collect();
    all.retain(|(n, _)| *n != 0);
    all.sort_unstable_by(|a, b| b.cmp(a));
    // Without any call it turns inside its own image.
    crate::serial_println!("NT circle: {} places", all.len());
    for (n, key) in all.iter().take(60) {
        let name = IMPORTS.lock().get((key >> 48) as usize).map_or(String::from("?"), |import| import.name.clone());
        crate::serial_println!("NT circle: {} times {} from {:#x}", n, name, key & 0xffff_ffff_ffff);
    }
}
static IMPORTS: Spinlock<Vec<Import>> = Spinlock::new(Vec::new());
static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
static SHOWN: AtomicU32 = AtomicU32::new(0);

core::arch::global_asm!(
    ".balign 16",
    "nt_call_entries:",
    ".set nt_call_number, 0",
    ".rept {entries}",
    ".balign 16",
    "movl $nt_call_number, %r11d",
    "jmp nt_call_common",
    ".set nt_call_number, nt_call_number + 1",
    ".endr",
    ".balign 16",
    "nt_call_common:",
    "pushq %r9",
    "pushq %r8",
    "pushq %rdx",
    "pushq %rcx",
    "subq $40, %rsp",
    "movl %r11d, %ecx",
    "leaq 40(%rsp), %rdx",
    "call {show}",
    "addq $40, %rsp",
    "popq %rcx",
    "popq %rdx",
    "popq %r8",
    "popq %r9",
    "jmpq *%rax",
    // Back from a function. Its result stays in rax.
    ".balign 16",
    "nt_call_return:",
    "pushq %rax",
    "subq $40, %rsp",
    "movq %rax, %rcx",
    "call {answer}",
    "addq $40, %rsp",
    "movq %rax, %r11",
    "popq %rax",
    "jmpq *%r11",
    entries = const ENTRIES,
    show = sym show,
    answer = sym answer,
    options(att_syntax)
);
extern "C" {
    static nt_call_entries: u8;
    static nt_call_return: u8;
    static __text_end: u8;
}

/// Name the call and return where it goes. `stack` holds the four arguments
/// in registers, the return address, their room and the further arguments.
unsafe extern "win64" fn show(number: u32, stack: *mut u64) -> u64 {
    COUNTS[number as usize % ENTRIES].fetch_add(1, Ordering::Relaxed);
    if COUNTING.load(Ordering::Relaxed) {
        place(number, stack.add(4).read());
    }
    let (name, target) = {
        let list = IMPORTS.lock();
        let import = &list[number as usize];
        if import.quiet {
            let a = |i: usize| stack.add(i).read();
            let at = NEXT.fetch_add(1, Ordering::Relaxed) as usize % RECENT;
            let tid = crate::task::scheduler::current_tid().into();
            let all = [number.into(), tid, a(0), a(1), a(2), a(4), stack as u64];
            LATEST[at].iter().zip(all).for_each(|(to, value)| to.store(value, Ordering::Relaxed));
            return import.target;
        }
        (import.name.clone(), import.target)
    };
    // The same call many times in a row says nothing new.
    if (LAST.swap(number as usize, Ordering::Relaxed) != number as usize || name.starts_with('_'))
        && SHOWN.fetch_add(1, Ordering::Relaxed) < LINES
    {
        let a = |i: usize| stack.add(i).read();
        crate::serial_println!(
            "NT call {} {:#x} {:#x} {:#x} {:#x} {:#x} {:#x} from {:#x}",
            name, a(0), a(1), a(2), a(3), a(9), a(10), a(4)
        );
        // The text a driver writes for its developers often names the reason.
        if name == "_vsnprintf_s" {
            let format = core::ffi::CStr::from_ptr(a(3) as *const core::ffi::c_char);
            crate::serial_println!("NT call   text {}", String::from_utf8_lossy(format.to_bytes()).trim_end());
        }
    }
    // Functions with an underscore may leave the code of their caller.
    if !name.starts_with('_') && ANSWERS.load(Ordering::Relaxed) < LINES {
        let tid = crate::task::scheduler::current_tid();
        OPEN.lock().push(Open { tid, number, back: stack.add(4).read() });
        stack.add(4).write(&raw const nt_call_return as u64);
    }
    target
}

/// Calls that are only counted, for the moment when the driver reports trouble:
/// function, thread, three arguments, caller and stack
const RECENT: usize = 512;
static LATEST: [[AtomicU64; 7]; RECENT] = [const { [const { AtomicU64::new(0) }; 7] }; RECENT];
static NEXT: AtomicU32 = AtomicU32::new(0);

/// The last of them on this thread, the oldest first
pub(super) fn latest() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let tid = u64::from(crate::task::scheduler::current_tid());
    let next = NEXT.load(Ordering::Relaxed) as usize;
    let all = (1..=RECENT).map(|back| LATEST[next.wrapping_sub(back) % RECENT].each_ref().map(|v| v.load(Ordering::Relaxed)));
    let own: Vec<[u64; 7]> = all.filter(|c| c[1] == tid && c[5] != 0).take(60).collect();
    for [number, _, a, b, c, from, stack] in own.into_iter().rev() {
        let name = IMPORTS.lock().get(number as usize).map(|i| i.name.clone()).unwrap_or_default();
        crate::serial_println!("NT before {} {:#x} {:#x} {:#x} from {:#x} stack {:#x}", name, a, b, c, from, stack);
    }
}

/// A call whose answer is not there yet
struct Open {
    tid: u32,
    number: u32,
    back: u64,
}
static OPEN: Spinlock<Vec<Open>> = Spinlock::new(Vec::new());
static ANSWERS: AtomicU32 = AtomicU32::new(0);

/// The calling thread does not come back from its calls.
pub(super) fn forget_thread() {
    let tid = crate::task::scheduler::current_tid();
    OPEN.lock().retain(|c| c.tid != tid);
}
/// A function returns: name it if it failed, and say where the driver goes on.
unsafe extern "win64" fn answer(value: u64) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    let call = {
        let mut open = OPEN.lock();
        // Calls of one thread end in reverse order.
        let last = open.iter().rposition(|c| c.tid == tid);
        last.map(|i| open.remove(i))
    };
    let Some(call) = call else { super::context::finish() };
    let high = value >> 32;
    let failed = (high == 0 || high == 0xffff_ffff) && (0xc000_0000..0xc100_0000).contains(&(value as u32));
    // An address that is missing
    const GIVES: [&str; 8] =
        ["ExAllocate", "MmAllocate", "MmMap", "IoAllocate", "IoBuild", "IoGetAttached", "MmGetSystem", "MmGetPhysical"];
    if failed || value == 0 {
        let name = IMPORTS.lock()[call.number as usize].name.clone();
        if (failed || GIVES.iter().any(|g| name.starts_with(g))) && ANSWERS.fetch_add(1, Ordering::Relaxed) < LINES {
            crate::serial_println!("NT answer {} {:#x} to {:#x}", name, value, call.back);
        }
    }
    call.back
}

static ON: AtomicBool = AtomicBool::new(false);

/// The same for a function that a running driver looks up by its name.
pub(super) fn follow_found(name: &str, target: u64) -> u64 {
    if ON.load(Ordering::Relaxed) { follow(name, target) } else { target }
}

/// The entry for an imported function. Variables stay as they are.
pub(super) fn follow(name: &str, target: u64) -> u64 {
    ON.store(true, Ordering::Relaxed);
    let end = &raw const __text_end as u64;
    let mut list = IMPORTS.lock();
    // The first gets its argument in a register that a call may change. The
    // others come between all calls and say nothing.
    // Reading its hundreds of settings slows down the start of a card.
    const QUIET: [&str; 33] = [
        "ZwClose", "ZwOpenKey", "ZwQueryValueKey", "IoOpenDeviceRegistryKey", "IoOpenDriverRegistryKey",
        "RtlCopyUnicodeString", "RtlAppendUnicodeToString", "RtlAppendUnicodeStringToString", "EtwWrite",
        "KeSetPriorityThread", "KeQueryPriorityThread", "ExReleaseResourceLite", "ExAcquireResourceExclusiveLite",
        "ExAcquireResourceSharedLite", "KeReleaseSpinLock", "KeAcquireSpinLockRaiseToDpc", "RtlCompareMemory",
        "RtlCaptureStackBackTrace", "KeAcquireSpinLockAtDpcLevel", "KeReleaseSpinLockFromDpcLevel",
        "ExAllocatePool2", "ExFreePoolWithTag", "KeQueryTimeIncrement", "RtlInitUnicodeString",
        "__chkstk",
        "KeGetCurrentIrql", "KfRaiseIrql", "KeLowerIrql", "KeGetCurrentProcessorNumberEx", "PsGetCurrentProcessId",
        "KeEnterCriticalRegion", "KeLeaveCriticalRegion", "KeQueryPerformanceCounter",
    ];
    if target >= end || list.len() == ENTRIES || name == "__chkstk" {
        return target;
    }
    list.push(Import { name: name.into(), target, quiet: QUIET.contains(&name) });
    &raw const nt_call_entries as u64 + (list.len() as u64 - 1) * 16
}
