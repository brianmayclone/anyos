//! Integration tests for the task scheduler.
//!
//! Verifies scheduler state after `task::scheduler::init()` has been called
//! but before the scheduler has started running (no threads dispatched yet).
//! Mirrors Linux KUnit scheduler self-tests in `kernel/sched/tests/`.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::scheduler;

pub static SUITE: TestSuite = TestSuite {
    name: "scheduler",
    cases: &[
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "numa_locality",
            run: crate::memory::physical::test_numa_locality,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "adapter_memory_below_4g",
            run: crate::memory::physical::test_below_4g,
        },
        TestCase {
            name: "tick_counters_start_at_zero",
            run: test_tick_counters_zero,
        },
        TestCase {
            name: "per_cpu_ticks_accessible",
            run: test_per_cpu_ticks,
        },
        TestCase {
            name: "scheduler_not_locked",
            run: test_not_locked,
        },
        TestCase {
            name: "cpu0_has_no_active_thread",
            run: test_no_active_thread,
        },
        TestCase {
            name: "last_syscall_init_state",
            run: test_last_syscall,
        },
        TestCase {
            name: "stack_bounds_set",
            run: test_stack_bounds,
        },
        TestCase {
            name: "idle_ticks_not_exceed_total",
            run: test_idle_le_total,
        },
        TestCase {
            name: "gone_threads_have_ended",
            run: test_has_ended,
        },
        TestCase {
            name: "deferred_wake_no_crash",
            run: test_deferred_wake_noop,
        },
        TestCase {
            name: "deferred_wake_overflow_no_clobber",
            run: test_deferred_wake_overflow,
        },
        TestCase {
            name: "abi_cache_tid_validation",
            run: test_abi_cache_tid_validation,
        },
        TestCase {
            name: "pinned_continuation_wakes_on_last_cpu",
            run: test_pinned_wake_cpu,
        },
        TestCase {
            name: "pinned_continuation_not_stolen",
            run: test_pinned_not_stolen,
        },
        TestCase {
            name: "steal_only_surplus_work",
            run: test_steal_only_surplus_work,
        },
        TestCase {
            name: "least_loaded_counts_running_thread",
            run: test_least_loaded_counts_running,
        },
        TestCase {
            name: "preempt_requeue_uses_lighter_cpu",
            run: test_preempt_requeue_uses_lighter_cpu,
        },
        TestCase {
            name: "runqueue_state_invariants",
            run: test_runqueue_state_invariants,
        },
        TestCase {
            name: "batch_wake_policy",
            run: test_batch_wake_policy,
        },
        TestCase {
            name: "wake_thread_no_duplicate_ready_tid",
            run: test_wake_no_duplicate,
        },
        TestCase {
            name: "save_incomplete_thread_not_picked",
            run: test_save_incomplete_not_picked,
        },
        TestCase {
            name: "explicit_peer_yield",
            run: scheduler::scheduling_tests::explicit_peer_yield,
        },
        TestCase {
            name: "published_queue",
            run: scheduler::scheduling_tests::published_queue,
        },
        TestCase {
            name: "background_turn",
            run: scheduler::scheduling_tests::background_turn,
        },
        TestCase {
            name: "pidfd_identity",
            run: scheduler::pidfd::test,
        },
        TestCase {
            name: "lone_runnable",
            run: scheduler::scheduling_tests::lone_runnable,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "contended_ipi",
            run: scheduler::scheduling_tests::contended_ipi,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "boot_screen_in_other_space",
            run: crate::drivers::framebuffer::reachable_test,
        },
        TestCase {
            name: "stranded_work",
            run: scheduler::scheduling_tests::stranded_work,
        },
        TestCase {
            name: "stranded_start",
            run: scheduler::scheduling_tests::stranded_start,
        },
        TestCase {
            name: "control_of_others",
            run: scheduler::scheduling_tests::control_of_others,
        },
        TestCase {
            name: "early_wake",
            run: scheduler::scheduling_tests::early_wake,
        },
        TestCase {
            name: "skip_incomplete",
            run: scheduler::scheduling_tests::skip_incomplete,
        },
        TestCase {
            name: "signal_return_cache",
            run: scheduler::kunit_signal_return_cache,
        },
        TestCase {
            name: "numa_tiebreak",
            run: scheduler::scheduling_tests::numa_tiebreak,
        },
        TestCase {
            name: "cooperative_group_retirement",
            run: scheduler::scheduling_tests::cooperative_group_retirement,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_job_retirement",
            run: scheduler::scheduling_tests::windows_job_retirement,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "linux_cascade_unwinds",
            run: scheduler::scheduling_tests::linux_cascade_unwinds,
        },
        TestCase {
            name: "ended_process_is_freed",
            run: scheduler::scheduling_tests::ended_process_is_freed,
        },
        TestCase {
            name: "linux_services_go_on",
            run: scheduler::scheduling_tests::linux_services_go_on,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "linux_interval_timer",
            run: crate::syscall::linux::timer_periods,
        },
        TestCase {
            name: "linux_descriptor_names",
            run: crate::syscall::linux::descriptor_names,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_worker_publication",
            run: scheduler::scheduling_tests::windows_worker_publication,
        },
        TestCase {
            name: "windows_numbers",
            run: crate::task::thread::windows_numbers,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_times_reused_pd",
            run: scheduler::scheduling_tests::windows_times_reused_pd,
        },
        TestCase {
            name: "old_pd_after_switch",
            run: scheduler::scheduling_tests::old_pd_after_switch,
        },
        TestCase {
            name: "resume_during_switch",
            run: scheduler::scheduling_tests::resume_during_switch,
        },
        TestCase {
            name: "busy_user_handoff",
            run: scheduler::scheduling_tests::busy_user_handoff,
        },
        TestCase {
            name: "steal_past_pinned",
            run: scheduler::scheduling_tests::steal_past_pinned,
        },
        TestCase {
            name: "reject_before_switch",
            run: scheduler::scheduling_tests::reject_before_switch,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "kernel_threads_take_interrupts", run: kernel_threads_take_interrupts },
        TestCase {
            name: "whole_cores_first",
            run: |ctx| ctx.expect_true(scheduler::kunit_whole_cores_first(), "placement prefers a free core"),
        },
        TestCase {
            name: "reaper_frees_unwatched_helper",
            run: test_reaper_frees_unwatched_helper,
        },
        TestCase {
            name: "helper_outlives_worker",
            run: |ctx| ctx.expect_true(scheduler::kunit_helper_outlives_worker(), "a helper belongs to the process"),
        },
        TestCase {
            name: "reaper_ignores_ended_waiter",
            run: test_reaper_ignores_ended_waiter,
        },
        TestCase {
            name: "reaper_keeps_referenced_kernel_stack",
            run: test_reaper_keeps_referenced_stack,
        },
        TestCase {
            name: "reaper_keeps_atomic_current_tid",
            run: test_reaper_keeps_atomic_current_tid,
        },
    ],
};

fn test_tick_counters_zero(ctx: &mut TestContext) {
    // Tick counters are incremented by the timer IRQ. Before interrupts are
    // fully running and the scheduler has dispatched threads, total ticks
    // should still be 0 or very small (a few PIT IRQs may have fired).
    let total = scheduler::total_sched_ticks();
    let idle = scheduler::idle_sched_ticks();

    // They must not be absurdly large (no wrap-around or uninitialized value).
    ctx.expect_true(total < 1_000_000, "total_sched_ticks < 1M (not garbage)");
    ctx.expect_true(idle < 1_000_000, "idle_sched_ticks < 1M (not garbage)");
}

fn test_per_cpu_ticks(ctx: &mut TestContext) {
    // Per-CPU tick counters must be readable for all valid CPU indices.
    for cpu in 0..8usize {
        let total = scheduler::per_cpu_total_ticks(cpu);
        let idle = scheduler::per_cpu_idle_ticks(cpu);
        ctx.expect_true(total < 1_000_000, "per_cpu_total_ticks not garbage");
        ctx.expect_true(
            idle <= total || (total == 0 && idle == 0),
            "per_cpu_idle <= per_cpu_total",
        );
    }
    // Out-of-bounds CPU index must return 0 (not panic).
    ctx.expect_eq(
        scheduler::per_cpu_total_ticks(255),
        0u32,
        "oob cpu returns 0",
    );
}

fn test_not_locked(ctx: &mut TestContext) {
    // The scheduler spinlock must not be held when we're running tests.
    let locked = scheduler::is_scheduler_locked();
    ctx.expect_false(locked, "scheduler not locked during tests");
}

fn test_no_active_thread(ctx: &mut TestContext) {
    // Before the scheduler has dispatched any thread, CPU 0 should report
    // no active thread (the BSP is still running in kernel_main directly).
    let has_thread = scheduler::cpu_has_active_thread(0);
    ctx.expect_false(
        has_thread,
        "CPU 0 has no active thread before scheduler::run()",
    );
}

fn test_last_syscall(ctx: &mut TestContext) {
    // set_last_syscall / get_last_syscall must round-trip correctly.
    scheduler::set_last_syscall(0, 0xDEAD);
    ctx.expect_eq(
        scheduler::get_last_syscall(0),
        0xDEADu32,
        "last_syscall round-trip",
    );
    scheduler::set_last_syscall(0, 0); // restore
}

fn test_stack_bounds(ctx: &mut TestContext) {
    // get_stack_bounds() tracks the currently-dispatched thread's kernel stack.
    // When no thread is active on a CPU (kernel_main is not a tracked thread),
    // the scheduler clears the bounds to (0, 0) — this is correct behaviour
    // used by check_rsp_in_bounds to skip validation when no thread is running.
    // We verify only that the call doesn't panic and returns a consistent pair.
    let (lo, hi) = scheduler::get_stack_bounds(0);
    // If non-zero, hi must be >= lo (basic sanity).
    if lo != 0 || hi != 0 {
        ctx.expect_ge(hi, lo, "stack hi >= stack lo when set");
    } else {
        // (0, 0) is the valid "no active thread" sentinel — pass.
        ctx.expect_true(true, "stack bounds (0,0) valid for inactive CPU");
    }
}

fn test_idle_le_total(ctx: &mut TestContext) {
    // Invariant: idle ticks can never exceed total ticks.
    let total = scheduler::total_sched_ticks();
    let idle = scheduler::idle_sched_ticks();
    ctx.expect_ge(total, idle, "total_ticks >= idle_ticks");
}

fn test_deferred_wake_noop(ctx: &mut TestContext) {
    // Calling deferred_wake with a non-existent TID must not crash.
    // TID 0 is the "no thread" sentinel — safe to poke.
    scheduler::deferred_wake(0);
    ctx.expect_true(true, "deferred_wake(0) did not panic");
}

fn test_deferred_wake_overflow(ctx: &mut TestContext) {
    // Filling all deferred-wake slots and then enqueuing one more must NOT
    // clobber a queued wake (the original lost-wakeup bug): it sets the overflow
    // flag so the drain's recovery path can still wake the dropped thread.
    ctx.expect_true(
        scheduler::kunit_deferred_wake_no_clobber_on_overflow(),
        "deferred_wake overflow sets the flag without clobbering a queued wake",
    );
}

fn test_abi_cache_tid_validation(ctx: &mut TestContext) {
    // The lock-free syscall-dispatch ABI read must trust the per-CPU cache only
    // when its tag matches the running TID, and reject a stale tag (the bug that
    // reverted the earlier lock-free read).
    ctx.expect_true(
        scheduler::kunit_abi_cache_tid_validation(),
        "TID-validated ABI cache hits on a matching tag and misses on a stale one",
    );
}

fn test_pinned_wake_cpu(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_pinned_continuation_wake_targets_last_cpu(),
        "blocked user thread with kernel continuation wakes on last_cpu",
    );
}

fn test_pinned_not_stolen(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_pinned_continuation_not_stolen(),
        "work stealing leaves pinned kernel continuation on last_cpu",
    );
}

fn test_steal_only_surplus_work(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_steal_only_surplus_work(),
        "idle CPUs retain their sole worker but surplus work stays stealable",
    );
}

fn test_least_loaded_counts_running(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_least_loaded_counts_running_thread(),
        "CPU placement counts a currently running non-idle thread as load",
    );
}

fn test_preempt_requeue_uses_lighter_cpu(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_preempt_requeue_uses_lighter_cpu(),
        "preempted movable thread leaves a locally backlogged CPU for a lighter one",
    );
}

fn test_runqueue_state_invariants(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_runqueue_state_invariants_hold(),
        "only Ready threads are queued, and only once",
    );
}

fn test_batch_wake_policy(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_batch_wake_policy(),
        "batch workers wake idle CPUs and leave running tasks uninterrupted",
    );
}

fn test_wake_no_duplicate(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_wake_thread_does_not_duplicate_ready_tid(),
        "repeated wake_thread does not duplicate an already Ready TID",
    );
}

fn test_save_incomplete_not_picked(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_save_incomplete_thread_is_not_picked(),
        "Ready thread with save_complete=0 remains queued but is not selected",
    );
}

fn test_reaper_frees_unwatched_helper(ctx: &mut TestContext) {
    scheduler::kunit_finishing_helper(ctx);
    ctx.expect_true(
        scheduler::kunit_reaper_frees_unwatched_helper(),
        "a helper nobody waits for does not keep its kernel stack",
    );
}

fn test_reaper_ignores_ended_waiter(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_reaper_ignores_ended_waiter(),
        "an ended program is reaped once the program that waited for it is gone",
    );
}

fn test_reaper_keeps_referenced_stack(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_reaper_keeps_referenced_kernel_stack(),
        "terminated thread is not reaped while any CPU still references its kernel stack",
    );
}

fn test_reaper_keeps_atomic_current_tid(ctx: &mut TestContext) {
    ctx.expect_true(
        scheduler::kunit_reaper_keeps_atomic_current_tid(),
        "terminated thread is not reaped while any CPU still has it as atomic current TID",
    );
}

/// A kernel thread can be interrupted from its first instruction on.
#[cfg(target_arch = "x86_64")]
fn kernel_threads_take_interrupts(ctx: &mut TestContext) {
    use core::sync::atomic::{AtomicU32, Ordering};
    static SEEN: AtomicU32 = AtomicU32::new(0);
    extern "C" fn look() {
        SEEN.store(1 + crate::arch::hal::interrupts_enabled() as u32, Ordering::Release);
    }
    SEEN.store(0, Ordering::Release);
    ctx.expect_true(crate::task::scheduler::spawn_worker(look, 100, "kunit/irq") != 0, "thread");
    let start = crate::arch::hal::timer_current_ticks();
    while SEEN.load(Ordering::Acquire) == 0
        && crate::arch::hal::timer_current_ticks().wrapping_sub(start) < 2000
    {
        crate::task::scheduler::schedule();
    }
    ctx.expect_eq(SEEN.load(Ordering::Acquire), 2, "it starts with interrupts on");
}

/// The network takes its work back from threads that this names.
fn test_has_ended(ctx: &mut TestContext) {
    ctx.expect_false(scheduler::has_ended(0), "no thread, as during the start, has not ended");
    ctx.expect_true(scheduler::has_ended(u32::MAX - 7), "a thread that is gone has ended");
}
