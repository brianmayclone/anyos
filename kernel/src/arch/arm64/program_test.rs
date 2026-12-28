//! Threads of a program compute on all processors, are interrupted there, and
//! then the program ends while they still run.

use crate::arch::hal;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem::{self, PAGE_NX, PAGE_USER, PAGE_WRITABLE, PTE_BORROWED};
use crate::memory::{heap, physical, physmap, vma};
use crate::sync::spinlock::Spinlock;
use crate::syscall::SYS_GETPID;
use crate::task::{abi::AbiPersonality, scheduler};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(super) const CODE: u64 = 0x5000_0000;
pub(super) const DATA: u64 = CODE + 0x1000;
/// One only counts, the others also fill all vector registers.
const WORKERS: usize = 4;
const ROUNDS: usize = 24;
/// Caches of the kernel are filled by then.
const WARM: usize = 6;
/// Less than one page for each program that is counted.
pub(crate) const TOLERATED: usize = ROUNDS - WARM - 1;

core::arch::global_asm!(
    ".equ PROGRAM_TEST_CALL, {call}",
    include_str!("program_test_code.S"),
    call = const SYS_GETPID,
);

extern "C" {
    static program_test_code: u8;
    static program_test_vectors: u8;
    static program_test_end: u8;
}

static TIDS: [AtomicU32; WORKERS] = [const { AtomicU32::new(0) }; WORKERS];
static STARTED: AtomicBool = AtomicBool::new(false);
static END: AtomicBool = AtomicBool::new(false);
static RESULT: Spinlock<Option<Result<usize, &'static str>>> = Spinlock::new(None);

/// First thread of the program. It stays in the kernel.
extern "C" fn leader() {
    for (i, tid) in TIDS.iter().enumerate() {
        // SAFETY: both labels are in the same piece of code.
        let vectors = unsafe { (&raw const program_test_vectors).offset_from(&raw const program_test_code) };
        let entry = if i == 0 { CODE } else { CODE + vectors as u64 };
        let stack = DATA + i as u64 * 64;
        let new = scheduler::create_thread_in_current_process(entry, stack, 0, "kunit/worker", 100);
        tid.store(new, Ordering::Release);
    }
    STARTED.store(true, Ordering::Release);
    while !END.load(Ordering::Acquire) {
        scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(1));
    }
    // Like the system call exit.
    scheduler::exit_process_group(7);
    scheduler::exit_current(7);
}

pub(super) fn soon(done: impl Fn() -> bool) -> bool {
    let start = hal::timer_elapsed_ns();
    while !done() {
        if hal::timer_elapsed_ns() - start > 5_000_000_000 {
            return false;
        }
        scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(1));
    }
    true
}

/// Pages nobody uses. The heap keeps what is given back to it.
fn available() -> usize {
    let (used, committed) = heap::heap_stats();
    physical::free_frame_count() + (committed - used) / 4096
}

fn counters(data: *mut u64, worker: usize) -> (u64, u64) {
    // SAFETY: the frame belongs to the test, 64 bytes to each worker.
    unsafe { (data.add(worker * 8).read_volatile(), data.add(worker * 8 + 1).read_volatile()) }
}

/// A program of one page of code and one page of data.
pub(super) struct Program {
    pub code: PhysAddr,
    pub data: PhysAddr,
}

impl Program {
    pub fn new(program: &[u8]) -> Result<Self, &'static str> {
        assert!(program.len() <= 4096);
        let code = physical::alloc_frame().ok_or("no memory")?;
        let data = physical::alloc_frame().ok_or("no memory")?;
        virtual_mem::zero_frame(code);
        virtual_mem::zero_frame(data);
        let page = physmap::phys_to_virt(code).ok_or("code")?.cast::<u8>();
        // SAFETY: a fresh frame of RAM.
        unsafe { page.copy_from_nonoverlapping(program.as_ptr(), program.len()) };
        super::mmu::sync_code(page.cast(), 4096);
        Ok(Self { code, data })
    }

    /// Runs `leader` as the first thread of a new process.
    pub fn start(&self, leader: extern "C" fn(), abi: AbiPersonality) -> Result<u32, &'static str> {
        let pd = virtual_mem::create_user_page_directory().ok_or("no memory")?;
        let rights = PAGE_USER | PAGE_WRITABLE | PAGE_NX | PTE_BORROWED;
        if !virtual_mem::map_page_in_pd(pd, VirtAddr::new(CODE), self.code, PAGE_USER | PTE_BORROWED)
            || !virtual_mem::map_page_in_pd(pd, VirtAddr::new(DATA), self.data, rights)
        {
            return Err("no page");
        }
        let first = scheduler::spawn_blocked(leader, 100, "kunit/program");
        vma::init_process(pd, 0x7000_0000);
        scheduler::set_thread_user_info(first, pd, 0x6000_0000);
        scheduler::set_thread_abi(first, abi);
        scheduler::wake_thread(first);
        Ok(first)
    }
}

fn round(number: usize, program: &Program) -> Result<(), &'static str> {
    virtual_mem::zero_frame(program.data);
    let words = physmap::phys_to_virt(program.data).ok_or("data")?.cast::<u64>();
    STARTED.store(false, Ordering::Release);
    END.store(false, Ordering::Release);
    TIDS.iter().for_each(|tid| tid.store(0, Ordering::Release));

    let first = program.start(leader, AbiPersonality::AnyOs)?;
    if !soon(|| STARTED.load(Ordering::Acquire)) {
        return Err("the program does not start");
    }
    // Every worker has been interrupted at least a few times by then.
    let until = hal::timer_current_ticks().wrapping_add(10);
    if !soon(|| {
        until.wrapping_sub(hal::timer_current_ticks()) as i32 <= 0
            && (0..WORKERS).all(|i| counters(words, i).0 > 100)
    }) {
        return Err("a thread does not run");
    }
    if number % 2 == 0 {
        END.store(true, Ordering::Release);
    } else {
        // From outside, while they run on other processors.
        TIDS.iter().for_each(|tid| { scheduler::kill_thread(tid.load(Ordering::Acquire)); });
        scheduler::kill_thread(first);
    }
    let gone = scheduler::thread_is_gone;
    if !soon(|| gone(first) && TIDS.iter().all(|tid| gone(tid.load(Ordering::Acquire)))) {
        return Err("a thread goes on after the end");
    }
    // The kernel keeps an ended program until somebody asks for its status.
    let status = scheduler::waitpid(first);
    if number % 2 == 0 && status != 7 {
        return Err("the status is lost");
    }
    if (0..WORKERS).any(|i| { let (memory, register) = counters(words, i); memory != register }) {
        return Err("an interruption changed a register");
    }
    // SAFETY: as in `counters`.
    let vectors = [0, 1, 2, 3].map(|i| unsafe { words.add(i * 8 + 2).read_volatile() });
    if vectors != [0; WORKERS] {
        crate::serial_println!("[kunit] round {}: changed vector registers or clock {:?}", number, vectors);
        return Err("a vector register changed or the clock is wrong");
    }
    Ok(())
}

/// Returns how many pages are missing afterwards.
pub(crate) fn programs_end_on_all_processors() -> Result<usize, &'static str> {
    // The caller is the idle thread. It does not run while programs do.
    scheduler::spawn(control, 110, "kunit/control");
    loop {
        if let Some(result) = RESULT.lock().take() {
            return result;
        }
        scheduler::schedule();
    }
}

extern "C" fn control() {
    // Releases stacks and address spaces beside the running programs. Usually
    // it starts after the tests, so this one is the last.
    scheduler::spawn(scheduler::deferred_reaper_thread, 120, "kunit/reaper");
    let result = all_rounds();
    *RESULT.lock() = Some(result);
    scheduler::exit_current(0);
}

fn all_rounds() -> Result<usize, &'static str> {
    super::linux_call_test::run()?;
    // SAFETY: both labels are in the same piece of code.
    let program = Program::new(unsafe {
        let from = &raw const program_test_code;
        core::slice::from_raw_parts(from, (&raw const program_test_end).offset_from(from) as usize)
    })?;
    let mut before = 0;
    for number in 0..ROUNDS {
        if number == WARM {
            // An ended thread keeps its stack for a second.
            scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(1500));
            before = available();
        }
        round(number, &program)?;
    }
    // The reaper releases the address spaces a little later.
    soon(|| available() + 8 >= before);
    let missing = before.saturating_sub(available());
    physical::free_frame(program.code);
    physical::free_frame(program.data);
    crate::serial_println!("[kunit] {} programs ended, {} pages missing", ROUNDS, missing);
    Ok(missing)
}
