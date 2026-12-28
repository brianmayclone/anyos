//! What the host of a virtual machine asks for, in files of QEMU's fw_cfg
//! below `opt/org.anyos/`:
//!
//! - `driver-development` with "1" allows to load and unload drivers.
//! - `driver` and `driver-name` are one driver to start with the system.
//! - `driver-program` is a Linux program that uses the driver. It starts when
//!   the driver runs. When it ends, the test ends as well.
//! - `driver-arguments` are words for this program.
//! - `driver-port` is an I/O port, as two bytes. The kernel writes a line to it
//!   for every loaded or unloaded driver, so that a debugger finds the code,
//!   for a crash, and for the program: where its page tables are, before it
//!   runs and before they go, and what it is about to fail at. A byte read from it is a request of the host, 0 is none.
//! - `verbose` with "1" is the detailed serial log from the first line on, as
//!   the entry "Verbose" of the boot menu.
//!
//! Software in the guest cannot do any of that, and there is no such host on
//! real hardware, where these ports may belong to another device.
use super::{live, program, services};
use crate::arch::x86::{
    idt::InterruptFrame,
    port::{inb, outb, outw},
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering::Relaxed};

const SELECT: u16 = 0x510;
const DATA: u16 = 0x511;
const DIRECTORY: u16 = 0x19;
const LARGEST: usize = 64 << 20;
/// Request to unload the driver and switch off.
const FINISH: u8 = 1;

static PORT: AtomicU16 = AtomicU16::new(0);
/// Programs can be started.
static READY: AtomicBool = AtomicBool::new(false);
/// Page tables of the running program.
static SPACE: AtomicU64 = AtomicU64::new(0);
/// Where the program has failed last.
static FAILED: AtomicU64 = AtomicU64::new(0);

fn select(item: u16) {
    unsafe { outw(SELECT, item) }
}
fn read(data: &mut [u8]) {
    // SAFETY: writes exactly the bytes of the slice.
    unsafe {
        core::arch::asm!("rep insb", in("dx") DATA, inout("rdi") data.as_mut_ptr() => _,
            inout("rcx") data.len() => _, options(nostack, preserves_flags))
    }
}
fn array<const N: usize>() -> [u8; N] {
    let mut data = [0; N];
    read(&mut data);
    data
}

/// Selects a file and returns its size.
fn open(name: &str) -> Option<usize> {
    if core::arch::x86_64::__cpuid(1).ecx >> 31 == 0 {
        return None;
    }
    select(0);
    if &array::<4>() != b"QEMU" {
        return None;
    }
    select(DIRECTORY);
    let files = u32::from_be_bytes(array());
    for _ in 0..files.min(4096) {
        let entry: [u8; 64] = array();
        let found = entry[8..].split(|&b| b == 0).next().unwrap_or(&[]);
        if found.strip_prefix(b"opt/org.anyos/") != Some(name.as_bytes()) {
            continue;
        }
        select(u16::from_be_bytes([entry[4], entry[5]]));
        return Some(u32::from_be_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize);
    }
    None
}

fn file(name: &str) -> Option<Vec<u8>> {
    let size = open(name)?;
    let mut data = Vec::new();
    if size > LARGEST || data.try_reserve_exact(size).is_err() {
        return None;
    }
    data.resize(size, 0);
    read(&mut data);
    Some(data)
}

/// Called first of all, before there is memory to allocate. A debugger then
/// learns of every crash, also of one while the system starts.
pub fn init() {
    if open("driver-port") == Some(2) {
        PORT.store(u16::from_le_bytes(array()), Relaxed);
    }
    if open("verbose") == Some(1) && array() == [b'1'] {
        crate::drivers::serial::set_verbose(true);
    }
}

pub(super) fn allows_development() -> bool {
    file("driver-development").is_some_and(|data| data == b"1")
}

/// The driver to start with the system, and its name.
pub(super) fn driver() -> Option<(String, Vec<u8>)> {
    let name = String::from_utf8(file("driver-name")?).ok()?;
    Some((name, file("driver")?))
}

pub fn ready() {
    READY.store(true, Relaxed);
}

fn tell(line: &str) {
    let port = PORT.load(Relaxed);
    if port != 0 {
        line.bytes().chain([b'\n']).for_each(|b| unsafe { outb(port, b) });
    }
}
/// The code is in place and does not run yet. A debugger can stop the machine
/// here to set breakpoints.
pub(super) fn loaded(name: &str, sections: &[u64]) {
    let places: Vec<String> = sections.iter().map(|at| format!("{at:x}")).collect();
    tell(&format!("load {name} {}", places.join(",")));
}
pub(super) fn unloaded(name: &str) {
    tell(&format!("unload {name}"));
}

/// Kernel code has failed. A debugger puts the processor back to the place of
/// the fault and stops there. Without one this returns.
pub fn fault(f: &InterruptFrame) {
    // No memory is allocated here, it could be what is broken.
    let port = PORT.load(Relaxed);
    if port == 0 || f.cs & 3 != 0 {
        return;
    }
    let put = |b: u8| unsafe { outb(port, b) };
    b"fault ".iter().for_each(|&b| put(b));
    for value in [
        f.rax, f.rbx, f.rcx, f.rdx, f.rsi, f.rdi, f.rbp, f.rsp, f.r8, f.r9, f.r10, f.r11, f.r12, f.r13, f.r14,
        f.r15, f.rip, f.rflags,
    ] {
        for shift in (0..16).rev() {
            put(b"0123456789abcdef"[(value >> (shift * 4)) as usize & 15]);
        }
        put(b',');
    }
    put(b'\n');
}
/// The program is in memory and does not run yet.
pub(super) fn program_starts(space: u64) {
    SPACE.store(space, Relaxed);
    tell(&format!("run {space:x}"));
}
/// The memory of a process is about to be freed.
pub fn space_released(space: u64) {
    if space != 0 && SPACE.compare_exchange(space, 0, Relaxed, Relaxed).is_ok() {
        tell("end now");
    }
}
/// The program has failed. True if it has to try again, because a debugger
/// stops it before the same instruction. The second time it fails for good.
pub fn program_fault(f: &InterruptFrame, signal: u32) -> bool {
    f.cs & 3 != 0 && fails(f.rip, f.rbp, f.rsp, signal)
}
/// The same when it ends itself with a signal, as `abort` does. `call` is the
/// address of the system call that it repeats.
pub fn program_gives_up(call: u64, frame: u64, top: u64, signal: u32) -> bool {
    fails(call, frame, top, signal)
}
fn fails(at: u64, frame: u64, top: u64, signal: u32) -> bool {
    let space = SPACE.load(Relaxed);
    if space == 0 || crate::memory::virtual_mem::current_cr3() & !0xfff != space {
        return false;
    }
    let again = FAILED.swap(at, Relaxed) != at;
    if again {
        tell(&format!("trap {at:x},{signal:x},{frame:x},{top:x}"));
    }
    again
}

/// Whether the program has failed at an instruction.
pub(super) fn program_failed() -> bool {
    FAILED.load(Relaxed) != 0
}

/// The same for a panic, which a debugger shows where it happens.
pub fn panicked() {
    let port = PORT.load(Relaxed);
    if port != 0 {
        b"panic now\n".iter().for_each(|&b| unsafe { outb(port, b) });
    }
}

/// Wait until the host ends the test or the driver did not start. Files are written and the result of the
/// driver's exit is known before the machine is switched off.
pub(super) fn follow(name: String) {
    if PORT.load(Relaxed) != 0 {
        let test: &'static Test = Box::leak(Box::new(Test {
            name,
            program: file("driver-program"),
            arguments: file("driver-arguments").and_then(|a| String::from_utf8(a).ok()).unwrap_or_default(),
        }));
        services::thread(wait, test);
    }
}
struct Test {
    name: String,
    program: Option<Vec<u8>>,
    arguments: String,
}
fn finish() -> bool {
    unsafe { inb(PORT.load(Relaxed)) == FINISH }
}
fn wait(test: usize) {
    // SAFETY: `follow` passes a test that is never freed.
    let Test { name, program, arguments } = unsafe { &*(test as *const Test) };
    while live::alive(name) && !finish() {
        if let Some(program) = program.as_ref().filter(|_| READY.load(Relaxed) && live::running(name)) {
            program::run(program, arguments, finish);
            break;
        }
        services::ak_sleep_us(50_000);
    }
    let code = live::unload(name);
    match code {
        0 => {}
        // It was rejected, and the log has told why.
        live::ENOENT => {}
        live::EOPNOTSUPP => {
            crate::serial_println!("Module {}: has no anyos_module_exit and cannot be unloaded", name)
        }
        live::EBUSY => crate::serial_println!("Module {}: is still busy and cannot be unloaded", name),
        _ => crate::serial_println!("Module {}: cannot be unloaded, error {}", name, code),
    }
    // Unloading gives up by itself when something remains. An exit that never
    // returns must not keep the machine.
    for _ in 0..500 {
        if code != 0 || !live::stopping(name) {
            break;
        }
        services::ak_sleep_us(10_000);
    }
    if live::stopping(name) {
        crate::serial_println!("Module {}: anyos_module_exit does not return", name);
    }
    crate::syscall::handlers::sys_shutdown(0);
}
