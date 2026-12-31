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
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

const ENTRIES: usize = 1024;
/// A driver that works calls thousands of times a second.
const LINES: u32 = 16000;

struct Import {
    name: String,
    target: u64,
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
    entries = const ENTRIES,
    show = sym show,
    options(att_syntax)
);
extern "C" {
    static nt_call_entries: u8;
    static __text_end: u8;
}

/// Name the call and return where it goes. `stack` holds the four arguments
/// in registers, the return address, their room and the further arguments.
unsafe extern "win64" fn show(number: u32, stack: *const u64) -> u64 {
    let (name, target) = {
        let list = IMPORTS.lock();
        let import = &list[number as usize];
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
        if name == "RtlInitUnicodeString" && a(1) != 0 {
            let units = (0..80).map(|i| (a(1) as *const u16).add(i).read_unaligned()).take_while(|u| *u != 0);
            let text: String = char::decode_utf16(units).map(|c| c.unwrap_or('?')).collect();
            crate::serial_println!("NT call   name {}", text);
        }
        if name == "EtwWrite" && a(3) <= 16 && a(9) != 0 {
            event(a(1) as *const u16, a(9) as *const [u64; 2], a(3) as usize);
        }
        if name == "_vsnprintf_s" {
            let format = core::ffi::CStr::from_ptr(a(3) as *const core::ffi::c_char);
            crate::serial_println!("NT call   text {}", String::from_utf8_lossy(format.to_bytes()).trim_end());
        }
    }
    target
}

/// What a driver reports to the event log: its number and the start of its data
unsafe fn event(descriptor: *const u16, data: *const [u64; 2], count: usize) {
    let mut line = alloc::format!("NT call   event {}", if descriptor.is_null() { 0 } else { descriptor.read() });
    for i in 0..count {
        let [at, bytes] = data.add(i).read();
        let bytes = (bytes as u32).min(96) as usize;
        if at == 0 || bytes == 0 {
            continue;
        }
        let raw = core::slice::from_raw_parts(at as *const u8, bytes);
        let text = raw.iter().take_while(|b| **b != 0).count();
        if text > 3 && raw[..text].iter().all(|b| (32..127).contains(b)) {
            line += &alloc::format!(" \"{}\"", String::from_utf8_lossy(&raw[..text]));
        } else {
            line.push(' ');
            raw.iter().for_each(|b| line += &alloc::format!("{:02x}", b));
        }
    }
    crate::serial_println!("{}", line);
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
    const QUIET: [&str; 9] = [
        "__chkstk",
        "KeGetCurrentIrql", "KfRaiseIrql", "KeLowerIrql", "KeGetCurrentProcessorNumberEx", "PsGetCurrentProcessId",
        "KeEnterCriticalRegion", "KeLeaveCriticalRegion", "KeQueryPerformanceCounter",
    ];
    if target >= end || list.len() == ENTRIES || QUIET.contains(&name) {
        return target;
    }
    list.push(Import { name: name.into(), target });
    &raw const nt_call_entries as u64 + (list.len() as u64 - 1) * 16
}
