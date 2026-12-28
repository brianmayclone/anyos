//! A Linux program calls the kernel with the numbers of ARM64.

use super::program_test::{soon, Program, CODE, DATA};
use crate::memory::{physical, physmap};
use crate::task::{abi::AbiPersonality, scheduler};
use core::sync::atomic::{AtomicU32, Ordering};

core::arch::global_asm!(include_str!("linux_call_test_code.S"));

extern "C" {
    static linux_call_test_code: u8;
    static linux_call_test_end: u8;
}

const EBADF: u64 = -9i64 as u64;
const ENOSYS: u64 = -38i64 as u64;
const NO_FILE: u64 = 99;

/// Where the filter lies: length, address of the instructions, instructions.
const FILTER: u64 = DATA + 0xc00;
const fn instruction(op: u64, yes: u64, no: u64, k: u64) -> u64 {
    op | yes << 16 | no << 24 | k << 32
}
/// Other results for getpid and a reserved number, the end for a program that
/// is not from ARM64.
const FILTER_CODE: [u64; 9] = [
    instruction(0x20, 0, 0, 4),
    instruction(0x15, 0, 6, 0xc000_00b7),
    instruction(0x20, 0, 0, 0),
    instruction(0x15, 2, 0, 172),
    instruction(0x15, 2, 0, 250),
    instruction(0x06, 0, 0, 0x7fff_0000),
    instruction(0x06, 0, 0, 0x5_0000 | 77),
    instruction(0x06, 0, 0, 0x5_0000 | 78),
    instruction(0x06, 0, 0, 0x8000_0000),
];

/// Name, number, arguments and a check of the result, which also gets the
/// number of the process.
type Call = (&'static str, u64, [u64; 6], fn(u64, u64) -> bool);

const CALLS: [Call; 12] = [
    ("getpid", 172, [0; 6], |r, pid| r == pid),
    ("gettid", 178, [0; 6], |r, pid| r != pid && r < 1 << 31),
    // fork for programs of anyOS
    ("fgetxattr", 10, [NO_FILE, 0, 0, 0, 0, 0], |r, _| r == EBADF),
    ("close", 57, [NO_FILE, 0, 0, 0, 0, 0], |r, _| r == EBADF),
    // getpid on x86-64
    ("umount2", 39, [0; 6], |r, _| (r as i64) < 0),
    ("reserved", 250, [0; 6], |r, _| r == ENOSYS),
    ("mmap", 222, [0, 8192, 3, 0x22, u64::MAX, 0], |r, _| r as i64 > 0 && r % 4096 == 0),
    ("no_new_privs", 167, [38, 1, 0, 0, 0, 0], |r, _| r == 0),
    ("seccomp", 277, [1, 0, FILTER, 0, 0, 0], |r, _| r == 0),
    ("filtered getpid", 172, [0; 6], |r, _| r == -77i64 as u64),
    // getpid on x86-64
    ("umount2 with filter", 39, [0; 6], |r, _| (r as i64) < 0 && r != -77i64 as u64),
    ("filtered reserved", 250, [0; 6], |r, _| r == -78i64 as u64),
];

/// What the program finds in TPIDRRO_EL0 after it has waited for its child.
const READ_ONLY_POINTER: u64 = 0x9abc;

static WORKER: AtomicU32 = AtomicU32::new(0);

extern "C" fn leader() {
    let new = scheduler::prepare_thread_in_current_process(CODE, DATA, 0, "kunit/linux", 100, false);
    scheduler::set_thread_user_gs_base(new, READ_ONLY_POINTER);
    scheduler::publish_worker(new);
    WORKER.store(new, Ordering::Release);
    loop {
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(10));
    }
}

/// Runs in a thread of its own, like the programs of `program_test`.
pub(super) fn run() -> Result<(), &'static str> {
    // SAFETY: both labels are in the same piece of code.
    let program = Program::new(unsafe {
        let start = &raw const linux_call_test_code;
        core::slice::from_raw_parts(start, (&raw const linux_call_test_end).offset_from(start) as usize)
    })?;
    let words = physmap::phys_to_virt(program.data).ok_or("data")?.cast::<u64>();
    // SAFETY: the frame belongs to the test and holds more calls than these.
    unsafe {
        for (i, (_, number, arguments, _)) in CALLS.iter().enumerate() {
            words.add(i * 8).write_volatile(*number);
            for (n, a) in arguments.iter().enumerate() {
                words.add(i * 8 + 1 + n).write_volatile(*a);
            }
        }
        words.add(CALLS.len() * 8).write_volatile(u64::MAX);
        let filter = words.add((FILTER - DATA) as usize / 8);
        filter.write_volatile(FILTER_CODE.len() as u64);
        filter.add(1).write_volatile(FILTER + 16);
        filter.add(2).cast::<[u64; 9]>().write_volatile(FILTER_CODE);
    }
    WORKER.store(0, Ordering::Release);
    let first = program.start(leader, AbiPersonality::LinuxX86_64)?;
    // SAFETY: as above.
    let result = |i: usize| unsafe { words.add(i * 8 + 7).read_volatile() };
    let done = soon(|| result(CALLS.len()) == 1);
    let worker = WORKER.load(Ordering::Acquire);
    scheduler::kill_thread(worker);
    scheduler::kill_thread(first);
    if !soon(|| scheduler::thread_is_gone(worker) && scheduler::thread_is_gone(first)) {
        return Err("the Linux program goes on after the end");
    }
    scheduler::waitpid(first);
    if !done {
        return Err("the Linux program did not finish its calls");
    }
    let mut right = true;
    for (i, (name, number, _, check)) in CALLS.iter().enumerate() {
        if !check(result(i), first as u64) {
            crate::serial_println!(
                "[kunit] Linux call {} ({}) returned {:#x} in process {}", name, number, result(i), first);
            right = false;
        }
    }
    // SAFETY: as above.
    let [child, waited, status, pointer, numbers, second, signals, restored] =
        core::array::from_fn(|i| unsafe { words.add(CALLS.len() * 8 + 8 + i).read_volatile() });
    if child as i64 <= 0 || waited != child || status as u32 != 7 << 8 {
        crate::serial_println!("[kunit] Linux child {:#x} waited {:#x} status {:#x}", child, waited, status);
        right = false;
    }
    if pointer != 0x5678 || numbers as u32 == 0 || numbers as u32 != (numbers >> 32) as u32 {
        crate::serial_println!("[kunit] Linux thread with pointer {:#x}, numbers {:#x}", pointer, numbers);
        right = false;
    }
    if second >> 32 != READ_ONLY_POINTER {
        crate::serial_println!("[kunit] Linux thread with second pointer {:#x}", second >> 32);
        right = false;
    }
    if signals != 10 + 11 || restored != 8192 + 0x1234 {
        crate::serial_println!("[kunit] Linux signals {}, registers afterwards {:#x}", signals, restored);
        right = false;
    }
    physical::free_frame(program.code);
    physical::free_frame(program.data);
    if right { Ok(()) } else { Err("a Linux call has a wrong result") }
}
