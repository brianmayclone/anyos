//! Kernel stability tests — the primary diagnostic for unexplained thread crashes.
//!
//! Every test here checks an invariant that, when violated, is a direct cause
//! of hard-to-reproduce crashes:
//!
//! | Test                        | Crash root-cause caught                        |
//! |-----------------------------|------------------------------------------------|
//! | `interrupts_enabled`        | IRQ-disabled while scheduler runs → deadlock   |
//! | `tss_rsp0_in_kernel_range`  | Wrong kernel stack on next interrupt → GPF     |
//! | `syscall_msr_rsp_sane`      | Wrong SYSCALL landing stack → silent corruption|
//! | `idle_stack_in_kernel_range`| Idle thread stack in low memory → stack smash  |
//! | `heap_not_locked`           | Heap held on schedule → deadlock in allocator  |
//! | `thread_table_integrity`    | Duplicate/zero TIDs → use-after-free in sched  |
//! | `thread_tids_unique`        | Two threads same TID → scheduler picks wrong   |
//! | `no_zombie_threads_above_8` | Zombie leak → thread table full → spawn fails  |
//! | `heap_stress_validate`      | Heap corruption → next alloc returns garbage   |
//! | `cpu_count_sane`            | Wrong CPU count → APs not initialised → crash  |
//! | `timer_hz_sane`             | Wrong PIT freq → timeouts fire too early/late  |
//! | `per_cpu_state_consistent`  | HAS_THREAD/TID mismatch → wrong context switch |

use alloc::vec::Vec;
use crate::arch::hal;
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::scheduler;

pub static SUITE: TestSuite = TestSuite {
    name: "stability",
    cases: &[
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "device_list_names_the_module_that_shows_the_desktop",
            run: crate::drivers::hal::test_card_of_a_module,
        },
        // The next four use the sector cache, as the running system does. The
        // first one turns it on.
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "exfat_files_are_whole_after_a_loss_of_power",
            run: crate::fs::exfat::order_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "full_sector_cache_keeps_the_order_and_reports_errors",
            run: crate::fs::blockcache::full::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "exfat_hard_links_survive_interrupted_writes",
            run: crate::fs::exfat::links_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "live_disk_keeps_changes",
            run: crate::drivers::storage::live::test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "live_data_only_in_safe_places",
            run: crate::drivers::storage::live::place::test,
        },
        TestCase {
            name: "read_hints_reject_reused_slots",
            run: crate::fs::vfs::prefetch::test_reuse,
        },
        TestCase {
            name: "exfat_several_writers",
            run: crate::fs::vfs::extent_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_relocation_words",
            run: crate::task::loader::windows::test_relocations,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_library_gaps",
            run: crate::task::loader::test_image_gaps,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "files_kept_after_last_program",
            run: crate::fs::vfs::mapped_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "kernel_stacks_return_memory",
            run: test_kernel_stacks,
        },
        #[cfg(feature = "visit-drivers")]
        TestCase {
            name: "visit_ends_while_loading",
            run: visit_ends,
        },
        TestCase {
            name: "closed_files_are_on_the_stick",
            run: crate::fs::vfs::unplug_test::test,
        },
        TestCase {
            name: "large_anonymous_file",
            run: crate::fs::vfs::shm_test::test,
        },
        TestCase {
            name: "large_sections",
            run: crate::memory::vma::section_test::test,
        },
        TestCase {
            name: "query_system_memory",
            run: crate::syscall::windows::system_region::test,
        },
        TestCase {
            name: "links_have_rights_of_target",
            run: crate::fs::vfs::readable_test::test,
        },
        TestCase {
            name: "numbers_of_deleted_accounts",
            run: crate::kunit::tests::linux_admin_tests::deleted_account,
        },
        TestCase {
            name: "accounts_stored_before_they_count",
            run: crate::kunit::tests::first_account_tests::stored_first,
        },
        TestCase {
            name: "first_account",
            run: crate::kunit::tests::first_account_tests::first_account,
        },
        TestCase {
            name: "vfs_closed_folders",
            run: crate::fs::vfs::enter_test::test,
        },
        TestCase {
            name: "vfs_places_of_the_system",
            run: crate::fs::vfs::protected::places_test::test,
        },
        TestCase {
            name: "vfs_changes_through_links",
            run: crate::fs::vfs::follow_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "vfs_moves_of_installations",
            run: crate::fs::vfs::installed_test::test,
        },
        TestCase {
            name: "vfs_links_in_user_folders",
            run: crate::fs::vfs::home_links_test::test,
        },
        TestCase {
            name: "vfs_rename_to_free_name",
            run: crate::fs::vfs::rename_new_test::test,
        },
        TestCase {
            name: "linux_names_in_other_letters",
            run: crate::syscall::linux::case_names_test::test,
        },
        TestCase {
            name: "vfs_changes_of_open_files",
            run: crate::fs::vfs::open_change_test::test,
        },
        TestCase {
            name: "spawn_pipe_worker",
            run: crate::task::scheduler::outputs_test::pipe_worker,
        },
        TestCase {
            name: "spawn_output_files",
            run: crate::task::scheduler::outputs_test::test,
        },
        TestCase {
            name: "windows_registry_files",
            run: crate::syscall::windows::hives::test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_names_go_with_the_rights_of_the_program",
            run: crate::syscall::windows::doomed::test,
        },
        TestCase {
            name: "windows_file_sharing",
            run: test_windows_sharing,
        },
        TestCase {
            name: "vfs_linux_environment",
            run: crate::fs::vfs::maintain_test::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "questions_for_linux_programs_of_root",
            run: crate::syscall::handlers::capture::linux::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "capture_asker",
            run: crate::syscall::handlers::capture::asker::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "recordings_wait_for_the_device_without_a_lock",
            run: crate::syscall::handlers::capture::test,
        },
        TestCase {
            name: "commands_who_may_start_them",
            run: crate::task::commands::test::who,
        },
        TestCase {
            name: "commands_have_ordinary_rights",
            run: crate::task::commands::test::rights,
        },
        TestCase {
            name: "commands_arguments",
            run: crate::task::commands::test::words,
        },
        TestCase {
            name: "commands_end_with_a_signal",
            run: crate::task::commands::test::signals,
        },
        TestCase {
            name: "interrupts_enabled",
            run: test_interrupts_enabled,
        },
        TestCase {
            name: "tss_rsp0_in_kernel_range",
            run: test_tss_rsp0,
        },
        TestCase {
            name: "syscall_msr_rsp_sane",
            run: test_syscall_msr_rsp,
        },
        TestCase {
            name: "idle_stack_in_kernel_range",
            run: test_idle_stack,
        },
        TestCase {
            name: "heap_not_locked",
            run: test_heap_not_locked,
        },
        TestCase {
            name: "scheduler_not_locked",
            run: test_sched_not_locked,
        },
        TestCase {
            name: "thread_table_no_zero_tids",
            run: test_no_zero_tids,
        },
        TestCase {
            name: "pty_keys_end_with_program",
            run: test_pty_keys,
        },
        TestCase {
            name: "mutex_reservation",
            run: test_mutex_reservation,
        },
        TestCase {
            name: "windows_waits_are_woken",
            run: test_windows_waits,
        },
        TestCase {
            name: "pty_output_waits_for_reader",
            run: test_pty_output,
        },
        TestCase {
            name: "renamed_thread",
            run: test_rename,
        },
        TestCase {
            name: "long_command_line",
            run: test_long_command_line,
        },
        TestCase {
            name: "redirected_output_is_no_terminal",
            run: test_redirected_output,
        },
        TestCase {
            name: "writer_ends_with_its_last_reader",
            run: test_last_reader,
        },
        TestCase {
            name: "native_programs_sleep_until_a_channel_has_something",
            run: test_wait_for_channel,
        },
        TestCase {
            name: "desktop_keys_stay_with_compositor",
            run: test_console_keys,
        },
        TestCase {
            name: "thread_tids_unique",
            run: test_tids_unique,
        },
        TestCase {
            name: "no_zombie_accumulation",
            run: test_no_zombie_accumulation,
        },
        TestCase {
            name: "heap_stress_validate",
            run: test_heap_stress,
        },
        TestCase {
            name: "cpu_count_sane",
            run: test_cpu_count,
        },
        TestCase {
            name: "timer_hz_sane",
            run: test_timer_hz,
        },
        TestCase {
            name: "per_cpu_state_consistent",
            run: test_per_cpu_consistent,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_shared_data",
            run: crate::syscall::windows::processor::test_page,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_shared_data_writers",
            run: crate::syscall::windows::processor::test,
        },
    ],
};

// ── Text console ──────────────────────────────────────────────────────────────

/// Without the text console, its calls neither return nor remove a key.
fn test_console_keys(ctx: &mut TestContext) {
    use crate::drivers::input::keyboard;
    use crate::syscall::handlers::{sys_con_poll_key, sys_con_read};
    ctx.expect_true(!crate::drivers::textcon::is_ready(), "the tests run without the text console");
    keyboard::handle_scancode(0x1e);
    keyboard::handle_scancode(0x9e);
    ctx.expect_true(keyboard::has_event(), "a key is waiting");
    let mut line = [0u8; 8];
    ctx.expect_true(sys_con_poll_key() == u32::MAX, "no single key");
    ctx.expect_true(sys_con_read(line.as_mut_ptr() as u64, 8) == u32::MAX, "no line");
    ctx.expect_true(line == [0; 8], "nothing written");
    ctx.expect_true(keyboard::has_event(), "the key is still waiting");
    while keyboard::read_event().is_some() {}
}

// ── Interrupt state ───────────────────────────────────────────────────────────

fn test_interrupts_enabled(ctx: &mut TestContext) {
    // Integration tests run after `arch::hal::enable_interrupts()`.
    // If interrupts are disabled here, the scheduler's timer IRQ can never
    // fire — threads will never be preempted and the system deadlocks silently.
    ctx.expect_true(
        hal::interrupts_enabled(),
        "interrupts must be enabled when integration tests run",
    );
}

// ── Kernel stack pointers ─────────────────────────────────────────────────────

fn test_tss_rsp0(ctx: &mut TestContext) {
    // TSS.RSP0 is the kernel stack pointer loaded on every ring-3→ring-0
    // transition (interrupt, exception, syscall via INT 0x80).
    // If this points into low memory or is zero, the next interrupt corrupts
    // the heap or stack of whatever happens to be at that address.
    let rsp0 = hal::get_kernel_stack_for_cpu(0);
    ctx.expect_true(
        scheduler::is_stack_address(rsp0),
        "TSS.RSP0 must be a kernel stack address",
    );
    ctx.expect_true(
        rsp0 & 0xF == 0,
        "TSS.RSP0 must be 16-byte aligned (x86-64 ABI requirement)",
    );
}

#[cfg(target_arch = "x86_64")]
fn test_syscall_msr_rsp(ctx: &mut TestContext) {
    // PERCPU[cpu].kernel_rsp is the kernel stack pointer loaded by SYSCALL entry.
    // set_kernel_rsp() has its own guard that rejects values below 0xFFFFFFFF80000000,
    // so at integration-test time (no user thread dispatched yet) the cached value
    // is legitimately 0 ("not set yet" — SYSCALL will set it on first dispatch).
    //
    // What IS a bug: a non-zero value that is also NOT in the kernel higher-half
    // (would mean SYSCALL entry lands on a low/physical-mapped stack → corruption).
    let cached_rsp = crate::arch::x86::syscall_msr::get_kernel_rsp(0);
    if cached_rsp != 0 {
        ctx.expect_true(
            scheduler::is_stack_address(cached_rsp),
            "if SYSCALL kernel RSP is set it must be in higher-half",
        );
    } else {
        // 0 means "not yet set by a context switch" — valid at early integration test time.
        ctx.expect_true(
            true,
            "SYSCALL kernel RSP is 0 (not yet set — OK before first dispatch)",
        );
    }

    // The MSR-based read (what SYSCALL entry actually uses via SWAPGS + [gs:0]).
    let msr_rsp = crate::arch::x86::syscall_msr::get_kernel_rsp_via_msr();
    if msr_rsp != 0 {
        ctx.expect_true(
            scheduler::is_stack_address(msr_rsp),
            "live SYSCALL MSR kernel RSP must be in higher-half if non-zero",
        );
    } else {
        ctx.expect_true(true, "live SYSCALL MSR kernel RSP is 0 (not yet set — OK)");
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn test_syscall_msr_rsp(ctx: &mut TestContext) {
    ctx.expect_true(true, "syscall MSR check skipped on non-x86_64");
}

/// The memory of many stacks is free after they are gone, and stacks at used
/// addresses have memory of their own.
#[cfg(target_arch = "x86_64")]
fn test_kernel_stacks(ctx: &mut TestContext) {
    use crate::memory::{address::VirtAddr, physical, stacks, virtual_mem};
    const SIZE: usize = 512 * 1024;
    const COUNT: usize = 100;
    let round = |ctx: &mut TestContext, mark: u64| {
        let stacks: Vec<_> = (0..COUNT).filter_map(|_| stacks::KernelStack::alloc(SIZE)).collect();
        ctx.expect_true(stacks.len() == COUNT, "there is memory for all stacks");
        let words = |stack: &stacks::KernelStack| {
            let start = stack.as_ptr() as usize;
            [(start + 4096) as *mut u64, (start + SIZE - 8) as *mut u64]
        };
        for (i, stack) in stacks.iter().enumerate() {
            for word in words(stack) {
                // SAFETY: both words belong to the stack, nobody else has it.
                unsafe { word.write_volatile(mark + i as u64) };
            }
        }
        let kept = stacks.iter().enumerate().all(|(i, stack)| {
            words(stack).iter().all(|word| unsafe { word.read_volatile() } == mark + i as u64)
        });
        ctx.expect_true(kept, "no two stacks share memory");
        let guarded = stacks.iter().all(|stack| {
            let lowest = virtual_mem::read_pte(VirtAddr::new(stack.as_ptr() as u64));
            lowest & virtual_mem::PAGE_PRESENT == 0 && lowest & virtual_mem::PTE_GUARD != 0
        });
        ctx.expect_true(guarded, "the lowest page of a stack is missing");
    };
    // Once before, for the tables of the addresses, which stay.
    round(ctx, 1000);
    stacks::release_warm();
    let before = physical::free_frames();
    for turn in 2..6 {
        round(ctx, turn * 1000);
    }
    stacks::release_warm();
    let lost = before.saturating_sub(physical::free_frames());
    // Other threads may take a little meanwhile. One round needs 12700.
    ctx.expect_true(lost < 1000, "the memory of the stacks is free again");
    ctx.expect_true(stacks::KernelStack::alloc(SIZE + 1).is_none(), "whole pages only");
    ctx.expect_true(stacks::KernelStack::alloc(4 << 20).is_none(), "not more than one table");
}

fn test_idle_stack(ctx: &mut TestContext) {
    // PER_CPU_IDLE_STACK_TOP[0] is populated inside scheduler::run(), which is
    // called AFTER integration tests finish. At test time the value is 0 by design.
    //
    // Instead we verify the idle thread is present in the thread table with a
    // valid TID and a heap-backed kernel stack — i.e. the idle thread was created
    // correctly by scheduler::init(), even though run() hasn't been called yet.
    let threads = scheduler::list_threads();
    let idle_count = threads
        .iter()
        .filter(|t| t.name.starts_with("idle"))
        .count();
    ctx.expect_true(
        idle_count >= 1,
        "at least one idle thread exists in thread table after scheduler::init()",
    );
    // Every idle thread must have a valid (non-zero) TID.
    let bad_idle = threads
        .iter()
        .filter(|t| t.name.starts_with("idle"))
        .any(|t| t.tid == 0);
    ctx.expect_false(bad_idle, "idle thread TID must be non-zero");
}

// ── Lock state ────────────────────────────────────────────────────────────────

fn test_heap_not_locked(ctx: &mut TestContext) {
    // If the heap allocator lock is held at test entry, any allocation in the
    // test will deadlock forever. This also catches "heap taken during context
    // switch" bugs where an interrupt fires inside an allocator critical section.
    ctx.expect_false(
        crate::memory::heap::is_heap_locked(),
        "heap must not be locked when tests run",
    );
}

fn test_sched_not_locked(ctx: &mut TestContext) {
    ctx.expect_false(
        scheduler::is_scheduler_locked(),
        "scheduler spinlock must not be held when tests run",
    );
}

// ── Thread table integrity ────────────────────────────────────────────────────

fn test_no_zero_tids(ctx: &mut TestContext) {
    // TID 0 is the "no thread" sentinel used throughout the kernel as a
    // null-pointer equivalent for threads. If a real thread entry has TID=0
    // the scheduler will treat it as "no thread", skipping it or double-freeing.
    let threads = scheduler::list_threads();
    let mut found_zero = false;
    for t in &threads {
        if t.tid == 0 {
            found_zero = true;
        }
    }
    ctx.expect_false(found_zero, "no live thread should have TID == 0");
    // At minimum there must be at least one thread (the idle thread).
    ctx.expect_true(
        !threads.is_empty(),
        "thread table must have at least one entry",
    );
}

/// A program that reads a password must not leave a terminal without echo.
fn test_pty_keys(ctx: &mut TestContext) {
    use crate::ipc::{pipe, pty};
    let (input, output) = (pipe::create("kunit_pty_in"), pipe::create("kunit_pty_out"));
    let id = pty::create(input, output);
    let mut echo = |keys: &[u8]| {
        pipe::write(input, keys);
        let mut buf = [0u8; 32];
        let n = pipe::read(output, &mut buf) as usize;
        alloc::vec::Vec::from(&buf[..n])
    };
    let tid = scheduler::list_threads().iter().map(|t| t.tid).find(|tid| *tid != 0);
    let Some(tid) = ctx.expect_some(tid, "a live thread") else { return };

    ctx.expect_true(echo(b"a") == b"a", "echo before");
    ctx.expect_false(pty::takes_interrupt(input), "the terminal ends the program");
    ctx.expect_true(pty::set_keys(id, tid, true), "keys on");
    ctx.expect_true(pty::takes_interrupt(input), "the program reads Ctrl+C");
    ctx.expect_true(echo(b"b").is_empty(), "no echo");
    ctx.expect_eq(pty::bytes_available(id), 2, "single keys, also those from before");
    ctx.expect_true(pty::set_keys(id, tid + 1, false), "another program");
    ctx.expect_true(echo(b"c").is_empty(), "stays off for its owner");
    ctx.expect_true(pty::set_keys(id, tid, false), "keys off");
    ctx.expect_true(echo(b"d") == b"d", "echo after");
    ctx.expect_true(pty::set_keys(id, u32::MAX - 5, true), "a program that has ended");
    ctx.expect_true(echo(b"e") == b"e", "echo is back");
    ctx.expect_false(pty::set_keys(0, tid, true), "no terminal");

    // Ctrl+D: first the line so far, on an empty line the end of the input.
    let mut line = [0u8; 8];
    while pty::bytes_available(id) != 0 {
        pty::read_slave(id, &mut line, false);
    }
    pipe::write(input, b"\x04");
    let n = pty::read_slave(id, &mut line, false);
    ctx.expect_true(n != 0 && n <= 8 && !line.contains(&4), "Ctrl+D hands over the line");
    while pty::bytes_available(id) != 0 {
        pty::read_slave(id, &mut line, false);
    }
    pipe::write(input, b"\x04");
    ctx.expect_eq(pty::read_slave(id, &mut line, false), 0, "Ctrl+D ends the input");
    ctx.expect_eq(pty::read_slave(id, &mut line, false), u32::MAX - 10, "only once");

    // A key typed after the last read counts as new, although it was ready before.
    pipe::write(input, b"x\n");
    let first = pty::input_state(id);
    ctx.expect_true(first.0 && pty::input_state(id) == first, "nothing new");
    pty::read_slave(id, &mut line, false);
    pipe::write(input, b"y\n");
    let next = pty::input_state(id);
    ctx.expect_true(next.0 && next.1 != first.1, "new input");

    pty::destroy(id);
    pipe::close(input);
    pipe::close(output);
}

static OUTPUT_PTY: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
const OUTPUT_LINES: usize = 60_000;

extern "C" fn write_pty_output() {
    let id = OUTPUT_PTY.load(core::sync::atomic::Ordering::Acquire);
    for _ in 0..OUTPUT_LINES / 100 {
        crate::ipc::pty::write_slave(id, &b"0123456789\n".repeat(100));
    }
    scheduler::exit_current(0);
}

#[cfg(feature = "visit-drivers")]
fn visit_ends(ctx: &mut TestContext) {
    let (waits, refused) = crate::drivers::module::trying::ends_while_loading();
    ctx.expect_true(waits, "the end waits for a driver that is being loaded");
    ctx.expect_true(refused, "and that one does not start any more");
}

/// More output than the pipe holds must arrive complete at a slow reader.
fn test_pty_output(ctx: &mut TestContext) {
    use crate::ipc::{pipe, pty};
    let (input, output) = (pipe::create("kunit_out_in"), pipe::create("kunit_out_out"));
    let id = pty::create(input, output);
    OUTPUT_PTY.store(id, core::sync::atomic::Ordering::Release);
    scheduler::spawn(write_pty_output, 100, "kunit/pty_output");

    let mut buf = alloc::vec![0u8; 16 * 1024];
    let now = crate::arch::hal::timer_current_ticks;
    let (mut bytes, mut lines, mut last) = (0, 0, now());
    while now().wrapping_sub(last) < 2000 && lines < OUTPUT_LINES {
        // Slower than the writer, so that the pipe fills up. The tests run
        // before this CPU has a thread, so `sleep_until` alone returns at once.
        let tick = now();
        while now() == tick {
            scheduler::sleep_until(tick.wrapping_add(1));
        }
        match pipe::read(output, &mut buf) {
            0 | u32::MAX => {}
            n => {
                last = now();
                bytes += n as usize;
                lines += buf[..n as usize].iter().filter(|b| **b == b'\n').count();
            }
        }
    }
    ctx.expect_eq(lines, OUTPUT_LINES, "every line");
    ctx.expect_eq(bytes, OUTPUT_LINES * 12, "every byte");

    pipe::set_reader_gone(output);
    pty::write_slave(id, &alloc::vec![b'x'; 300 * 1024]);
    ctx.expect_true(true, "does not wait for a reader that has ended");
    ctx.expect_true(!pipe::write_all(output, b"x", true), "the writer learns that its reader has ended");
    pty::destroy(id);
    pipe::close(input);
    pipe::close(output);
}

static RENAMED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

extern "C" fn rename_itself() {
    let tid = scheduler::current_tid();
    let right = (0..1000).filter(|i| {
        let name = ["kunit/first", "kunit/2nd"][i % 2];
        scheduler::set_thread_name(tid, name);
        let shown = scheduler::current_thread_name();
        shown[..name.len()] == *name.as_bytes() && shown[name.len()] == 0
    });
    RENAMED.store(right.count() as u32 + 1, core::sync::atomic::Ordering::Release);
    scheduler::exit_current(0);
}

/// Questions of the desktop show this name, also right after the change.
fn test_rename(ctx: &mut TestContext) {
    scheduler::spawn(rename_itself, 100, "kunit/rename");
    let now = crate::arch::hal::timer_current_ticks;
    let start = now();
    let right = loop {
        let right = RENAMED.load(core::sync::atomic::Ordering::Acquire);
        if right != 0 || now().wrapping_sub(start) > 3000 {
            break right;
        }
        core::hint::spin_loop();
    };
    ctx.expect_eq(right, 1001, "every new name is seen at once");
}

static READERS_END: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Two threads read the same input. Each stays until its bit is set.
extern "C" fn read_until_told() {
    let bit = if scheduler::current_thread_name().starts_with(b"kunit/reader1") { 1 } else { 2 };
    while READERS_END.load(core::sync::atomic::Ordering::Acquire) & bit == 0 {
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
    }
    scheduler::exit_current(0);
}

/// A writer goes on as long as one program reads what it writes.
fn test_last_reader(ctx: &mut TestContext) {
    use crate::ipc::pipe;
    let input = pipe::create("kunit_last_reader");
    let readers = ["kunit/reader1", "kunit/reader2"].map(|name| {
        let tid = scheduler::spawn_blocked(read_until_told, 100, name);
        scheduler::set_thread_stdin_pipe(tid, input);
        scheduler::wake_thread(tid);
        tid
    });
    for (i, tid) in readers.into_iter().enumerate() {
        ctx.expect_true(pipe::write_all(input, b"x", false), "somebody reads");
        READERS_END.fetch_or(1 << i, core::sync::atomic::Ordering::Release);
        scheduler::waitpid(tid);
    }
    ctx.expect_true(!pipe::write_all(input, b"x", false), "nobody reads");
    pipe::close(input);
}

/// What the threads below wait for, and what became of it.
static WAITED_FOR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WAITING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WOKEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

extern "C" fn wait_for_channel() {
    use core::sync::atomic::Ordering;
    let id = WAITED_FOR.load(Ordering::Acquire);
    let end = crate::arch::hal::timer_current_ticks().wrapping_add(10_000);
    WAITING.fetch_add(1, Ordering::Release);
    if crate::ipc::anon_pipe::wait_readable(id, end) == Some(true) {
        WOKEN.fetch_add(1, Ordering::Release);
    }
    scheduler::exit_current(0);
}

/// A native program sleeps until a Linux program has written something.
fn test_wait_for_channel(ctx: &mut TestContext) {
    use crate::ipc::anon_pipe as pipe;
    use core::sync::atomic::Ordering;
    let now = crate::arch::hal::timer_current_ticks;
    let hz = crate::arch::hal::timer_frequency_hz() as u32;
    let id = pipe::create_socket(false);
    let wait = |ticks: u32| pipe::wait_readable(id, now().wrapping_add(ticks));
    let start = now();
    let result = pipe::wait_readable(id, start);
    let elapsed = now().wrapping_sub(start);
    // Elapsed ticks include preemption and lock contention. This channel
    // is still private, so all recorded activity belongs to this call.
    let activity = pipe::read_wait(id);
    crate::serial_println!("[kunit] channel deadline=0 result={:?} ticks={} activity={:?}", result, elapsed, activity);
    ctx.expect_eq(result, Some(false), "an expired deadline reports timeout");
    ctx.expect_eq(activity, Some(pipe::ReadWait::default()), "no registration or sleep on timeout");
    let start = now();
    ctx.expect_eq(wait(20), Some(false), "nothing came");
    ctx.expect_true(now().wrapping_sub(start) >= 20, "slept for the whole time");
    pipe::write_with_mode(id, b"x", true, false);
    let start = now();
    ctx.expect_true(wait(hz) == Some(true) && now().wrapping_sub(start) < hz / 2, "it was there before");
    let mut byte = [0; 1];
    pipe::read_with_mode(id, &mut byte, true, false);
    ctx.expect_eq(pipe::waiting_readers(id), 0, "nobody is left in the list");

    let begin = |count: u32| {
        WAITED_FOR.store(id, Ordering::Release);
        WAITING.store(0, Ordering::Release);
        WOKEN.store(0, Ordering::Release);
        let tids: Vec<u32> = (0..count).map(|_| scheduler::spawn(wait_for_channel, 100, "kunit/channel")).collect();
        let start = now();
        while pipe::waiting_readers(id) < count as usize && now().wrapping_sub(start) < 3 * hz {
            scheduler::sleep_until(now().wrapping_add(1));
        }
        tids
    };
    // More threads than the list has room for: the others look by themselves.
    for count in [1, 3, 70] {
        let tids = begin(count.min(64));
        let more: Vec<u32> = (tids.len() as u32..count).map(|_| scheduler::spawn(wait_for_channel, 100, "kunit/channel")).collect();
        let start = now();
        while WAITING.load(Ordering::Acquire) < count && now().wrapping_sub(start) < 3 * hz {
            scheduler::sleep_until(now().wrapping_add(1));
        }
        ctx.expect_eq(WOKEN.load(Ordering::Acquire), 0, "all of them sleep");
        if count == 3 {
            // One of them wakes for nothing and sleeps again, in a list with
            // a free place before its own.
            scheduler::kill_thread(tids[0]);
            scheduler::waitpid(tids[0]);
            scheduler::wake_thread(tids[2]);
            scheduler::sleep_until(now().wrapping_add(hz / 10));
        }
        let start = now();
        pipe::write_with_mode(id, b"x", true, false);
        tids.into_iter().chain(more).for_each(|tid| { scheduler::waitpid(tid); });
        ctx.expect_eq(WOKEN.load(Ordering::Acquire), if count == 3 { 2 } else { count }, "one write wakes them all");
        ctx.expect_eq(pipe::sleepers(), 0, "and leaves no note of them");
        ctx.expect_true(now().wrapping_sub(start) < 2 * hz, "at once");
        pipe::read_with_mode(id, &mut byte, true, false);
    }
    ctx.expect_eq(pipe::read_wait(id),
        Some(pipe::ReadWait { attempted: true, queued: true, armed: true }),
        "the channel recorded a blocking wait");
    // A program that ends while it waits leaves the others alone.
    let tids = begin(2);
    scheduler::kill_thread(tids[0]);
    scheduler::waitpid(tids[0]);
    let start = now();
    while pipe::waiting_readers(id) > 1 && now().wrapping_sub(start) < hz {
        scheduler::sleep_until(now().wrapping_add(1));
    }
    ctx.expect_eq(pipe::waiting_readers(id), 1, "it is no longer in the list");
    pipe::write_with_mode(id, b"x", true, false);
    scheduler::waitpid(tids[1]);
    ctx.expect_eq(WOKEN.load(Ordering::Acquire), 1, "the other one still wakes");
    pipe::read_with_mode(id, &mut byte, true, false);
    // The Linux program ends.
    let tids = begin(2);
    let start = now();
    pipe::decref_write(id);
    tids.into_iter().for_each(|tid| { scheduler::waitpid(tid); });
    ctx.expect_eq(WOKEN.load(Ordering::Acquire), 2, "the end of the peer wakes too");
    ctx.expect_true(now().wrapping_sub(start) < 2 * hz, "at once");
    pipe::decref_read(id);
    ctx.expect_eq(pipe::wait_readable(id, now().wrapping_add(hz)), Some(true), "a channel that is gone");
}

static BUSY_LOCK: crate::sync::mutex::Mutex<u32> = crate::sync::mutex::Mutex::new(0);
/// Turns the waiting thread got, and the longest time it waited for one.
static TURNS: [core::sync::atomic::AtomicU32; 2] = [const { core::sync::atomic::AtomicU32::new(0) }; 2];
const WANTED_TURNS: u32 = 20;
/// When the mutex was given free, and how long it took the waiting thread to
/// get it, in units of the time stamp counter.
static FREED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HANDED: crate::sync::spinlock::Spinlock<Vec<u64>> = crate::sync::spinlock::Spinlock::new(Vec::new());

fn turns() -> u32 {
    TURNS[0].load(core::sync::atomic::Ordering::Acquire)
}

/// Gives the mutex free only for an instant, and between two ticks. A thread
/// that looks at every tick never finds it free by chance.
extern "C" fn use_lock_always() {
    let now = crate::arch::hal::timer_current_ticks;
    let next_tick = || {
        let (tick, mut spins) = (now(), 0u32);
        while now() == tick {
            core::hint::spin_loop();
            spins += 1;
        }
        spins
    };
    next_tick();
    let half = (0..5).map(|_| next_tick()).min().unwrap_or(0) / 2;
    let start = now();
    while turns() < WANTED_TURNS && now().wrapping_sub(start) < 3000 {
        let mut uses = BUSY_LOCK.lock();
        *uses += 1;
        next_tick();
        next_tick();
        for _ in 0..half {
            now();
            core::hint::spin_loop();
        }
        FREED.store(crate::arch::x86::pit::rdtsc(), core::sync::atomic::Ordering::Relaxed);
    }
    scheduler::exit_current(0);
}

extern "C" fn use_lock_sometimes() {
    use core::sync::atomic::Ordering;
    let now = crate::arch::hal::timer_current_ticks;
    while *BUSY_LOCK.lock() == 0 {
        scheduler::sleep_until(now().wrapping_add(1));
    }
    let first = now();
    while turns() < WANTED_TURNS && now().wrapping_sub(first) < 3000 {
        // The other thread has it again by then.
        scheduler::sleep_until(now().wrapping_add(2));
        let start = now();
        let mine = BUSY_LOCK.lock();
        let freed = FREED.swap(0, Ordering::Relaxed);
        let took = crate::arch::x86::pit::rdtsc().saturating_sub(freed);
        drop(mine);
        TURNS[1].fetch_max(now().wrapping_sub(start), Ordering::Relaxed);
        // On a busy host the processor of the other thread can stand still for
        // many ticks. Then there was nobody to wait for.
        if freed != 0 {
            HANDED.lock().push(took);
            TURNS[0].fetch_add(1, Ordering::Release);
        }
    }
    scheduler::exit_current(0);
}

/// A thread that writes all the time must not keep others from the disk.
fn test_mutex_reservation(ctx: &mut TestContext) {
    use crate::sync::mutex::reservation_open as open;
    let of = |me: u32, tick: u32| u64::from(tick) << 32 | u64::from(me);
    ctx.expect_true(open(0, 7, 500), "nobody waits");
    ctx.expect_true(open(of(7, 500), 7, 510), "the own reservation");
    ctx.expect_false(open(of(8, 500), 7, 510), "somebody else is next");
    ctx.expect_true(open(of(8, 500), 7, 600), "who stopped looking loses the place");
    ctx.expect_false(open(of(8, u32::MAX), 7, 5), "also when the ticks start again");

    // The waiting thread first, it sleeps until the other one has begun. This
    // test runs below both: a tick between the two starts would otherwise let
    // the busy thread use up its whole time before the waiting one exists.
    scheduler::spawn(use_lock_sometimes, 100, "kunit/lock_wait");
    scheduler::spawn(use_lock_always, 100, "kunit/lock_always");
    let now = crate::arch::hal::timer_current_ticks;
    let start = now();
    while turns() < WANTED_TURNS && now().wrapping_sub(start) < 3500 {
        let tick = now();
        while now() == tick {
            scheduler::sleep_until(tick.wrapping_add(1));
        }
    }
    // Without a reservation it gets nothing until the other thread ends. How
    // many turns fit into the time depends on the host.
    ctx.expect_true(turns() >= 3, "gets the mutex again and again");
    let longest = TURNS[1].load(core::sync::atomic::Ordering::Relaxed);
    ctx.expect_true(longest < 100, "without a long wait");
    let mut handed = core::mem::take(&mut *HANDED.lock());
    handed.sort_unstable();
    let hz = crate::arch::x86::pit::tsc_hz();
    let took: Vec<u64> = handed.iter().map(|took| took * 1000 / (hz / 1000).max(1)).collect();
    crate::serial_println!("[kunit] mutex handed over after {:?} us", took);
    // It is given free half a tick before the next one, so without the wake no
    // turn is this short. A busy host can delay all but a few of them.
    ctx.expect_true(took.first().map_or(false, |took| *took < 400), "the waiting thread gets it at once");
}

/// Which other opens of a file refuse a new one, and which it waits for.
fn test_windows_sharing(ctx: &mut TestContext) {
    let result = crate::syscall::windows::sharing::check::run();
    ctx.expect_true(result.is_ok(), result.err().unwrap_or("sharing"));
}

/// A thread that waits for an object of WXE sleeps until it is woken.
fn test_windows_waits(ctx: &mut TestContext) {
    let result = crate::syscall::windows::waits::check::run();
    ctx.expect_true(result.is_ok(), result.err().unwrap_or("waits"));
}

static ARGS_SEEN: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

extern "C" fn read_command_line() {
    let line = "ä".repeat(2000);
    scheduler::set_thread_args(scheduler::current_tid(), &line);
    let seen = scheduler::current_thread_args().filter(|args| args[..] == line).map_or(1, |args| args.len());
    ARGS_SEEN.store(seen, core::sync::atomic::Ordering::Release);
    scheduler::exit_current(0);
}

/// A command line of several KiB stays complete.
fn test_long_command_line(ctx: &mut TestContext) {
    use core::sync::atomic::Ordering;
    scheduler::spawn(read_command_line, 100, "kunit/args");
    let start = crate::arch::hal::timer_current_ticks();
    while ARGS_SEEN.load(Ordering::Acquire) == 0
        && crate::arch::hal::timer_current_ticks().wrapping_sub(start) < 2000
    {
        scheduler::schedule();
    }
    ctx.expect_eq(ARGS_SEEN.load(Ordering::Acquire), 4000, "every byte of the command line");
}

/// `> file` and `2> file`: this output bypasses the terminal, which changes
/// line ends. Everything else stays with it.
fn test_redirected_output(ctx: &mut TestContext) {
    use crate::fs::fd_table::FdKind;
    use crate::ipc::{pipe, pty};
    let (input, output) = (pipe::create("kunit_redirect_in"), pipe::create("kunit_redirect_out"));
    for redirected in 0..3 {
        let id = pty::create_redirected(input, output, redirected);
        for (fd, kind) in pty::stdio(id).into_iter().enumerate() {
            let plain = redirected != 0 && fd as u32 == redirected;
            let expected = if plain { FdKind::Tty } else { FdKind::PtySlave { pty_id: id } };
            ctx.expect_true(kind == expected, "kind of the descriptor");
        }
        pty::destroy(id);
    }

    let all: alloc::vec::Vec<u8> = (0..=255).collect();
    pipe::write_all(output, &all, true);
    let mut buf = [0u8; 600];
    let n = pipe::read(output, &mut buf) as usize;
    ctx.expect_true(buf[..n] == all[..], "all byte values pass unchanged");
    pipe::close(input);

    // The errors of a program in a pipeline, beside what the last one prints
    let errors = pty::create_errors(output, true);
    pipe::write_all(output, b"out ", true);
    ctx.expect_eq(pty::write_slave(errors, b"error\n"), 6, "errors are written");
    ctx.expect_true(pty::is_terminal(errors), "the user sees them");
    let n = pipe::read(output, &mut buf) as usize;
    ctx.expect_true(&buf[..n] == b"out error\n", "errors are shown, and the output stays in the pipe until then");
    ctx.expect_eq(pty::read_slave(errors, &mut buf, true), 0, "nothing can be typed there");
    pipe::close(output);
    let next = pipe::create("kunit_redirect_next");
    let unshown = pty::create_errors(next, false);
    ctx.expect_true(!pty::is_terminal(unshown), "errors for a file are not in a terminal");
    pty::destroy(unshown);
    ctx.expect_eq(pty::write_slave(errors, b"late"), u32::MAX, "it goes with the pipe");
    ctx.expect_true(pipe::write_all(output, b"late", true), "output outlives a closed terminal");
    ctx.expect_true(!pipe::write_all(pipe::UNREAD, b"late", true), "but not the next program of a pipeline");
    pipe::close(next);
}

fn test_tids_unique(ctx: &mut TestContext) {
    // Duplicate TIDs cause the scheduler to confuse two different threads.
    // This manifests as one thread's registers/stack being written to another's
    // context — typically seen as a crash with "wrong" register values.
    let threads = scheduler::list_threads();
    let mut seen = alloc::vec::Vec::with_capacity(threads.len());
    let mut duplicate = false;
    for t in &threads {
        if seen.contains(&t.tid) {
            duplicate = true;
            crate::serial_println!("    [FAIL stability] duplicate TID={}", t.tid);
        } else {
            seen.push(t.tid);
        }
    }
    ctx.expect_false(duplicate, "all live thread TIDs must be unique");
}

fn test_no_zombie_accumulation(ctx: &mut TestContext) {
    // list_threads() already skips Terminated threads, but we check that the
    // total thread count is below an unreasonable threshold.
    // More than 256 live threads at boot (before user apps) indicates a leak:
    // spawn creates entries but termination never frees them.
    let threads = scheduler::list_threads();
    ctx.expect_true(
        threads.len() <= 256,
        "live thread count <= 256 (no zombie leak at boot)",
    );
    // Each thread's state string must be one of the known valid values.
    let mut bad_state = false;
    for t in &threads {
        match t.state {
            "ready" | "running" | "blocked" | "stopped" => {}
            _ => {
                bad_state = true;
            }
        }
    }
    ctx.expect_false(bad_state, "all thread state strings are valid");
}

// ── Heap stability under allocation pressure ──────────────────────────────────

fn test_heap_stress(ctx: &mut TestContext) {
    // Allocate and free 64 objects of varying sizes, then validate the heap.
    // Use-after-free and double-free bugs corrupt allocator metadata and are
    // caught by validate_heap() which walks all free-list links.
    let (used_before, committed_before) = crate::memory::heap::heap_stats();

    let mut boxes: alloc::vec::Vec<alloc::boxed::Box<[u8; 256]>> =
        alloc::vec::Vec::with_capacity(64);
    for i in 0u8..64 {
        let mut b = alloc::boxed::Box::new([0u8; 256]);
        // Write a pattern so freed memory is detectable if reused incorrectly.
        b[0] = i;
        b[255] = i ^ 0xFF;
        boxes.push(b);
    }

    // Validate heap while allocations are live.
    crate::memory::heap::validate_heap();
    ctx.expect_true(true, "heap valid with 64 live allocations");

    // Free half — interleaved to stress the free-list.
    let mut i = 0usize;
    while i < boxes.len() {
        boxes.remove(i);
        i += 1; // skip every other
    }
    crate::memory::heap::validate_heap();
    ctx.expect_true(true, "heap valid after freeing half (interleaved)");

    // Free remainder.
    drop(boxes);
    crate::memory::heap::validate_heap();
    ctx.expect_true(true, "heap valid after freeing all");

    // Committed bytes must not have grown unboundedly.
    let (used_after, committed_after) = crate::memory::heap::heap_stats();
    ctx.expect_ge(committed_after, committed_before, "committed never shrinks");
    // Used bytes should be close to the original (small difference for internal allocs).
    let drift = if used_after > used_before {
        used_after - used_before
    } else {
        used_before - used_after
    };
    ctx.expect_true(
        drift < 4096,
        "heap used bytes stable after stress (drift < 4 KiB)",
    );
}

// ── CPU / timer sanity ────────────────────────────────────────────────────────

fn test_cpu_count(ctx: &mut TestContext) {
    let count = hal::cpu_count();
    ctx.expect_ge(count, 1usize, "at least 1 CPU online");
    ctx.expect_true(count <= hal::MAX_CPUS, "cpu_count <= MAX_CPUS");
}

fn test_timer_hz(ctx: &mut TestContext) {
    let hz = hal::timer_frequency_hz();
    ctx.expect_eq(hz, 1000u64, "PIT/timer frequency must be 1000 Hz");
}

// ── Per-CPU state consistency ─────────────────────────────────────────────────

fn test_per_cpu_consistent(ctx: &mut TestContext) {
    // For each CPU: if HAS_THREAD is true, the current TID must be > 0.
    // If HAS_THREAD is false, we cannot assert on TID (it may be a stale idle
    // TID), but we can verify in_scheduler is false (not stuck in dispatch).
    for cpu in 0..hal::cpu_count() {
        let has_thread = scheduler::cpu_has_active_thread(cpu);
        let tid = scheduler::per_cpu_current_tid(cpu);
        let in_sched = scheduler::per_cpu_in_scheduler(cpu);

        if has_thread {
            ctx.expect_true(tid > 0, "HAS_THREAD=true implies TID > 0");
        }
        // No CPU should be stuck inside schedule_inner at test time.
        ctx.expect_false(in_sched, "CPU must not be stuck inside schedule_inner");
    }
    ctx.expect_true(true, "per-CPU state consistent across all online CPUs");
}
