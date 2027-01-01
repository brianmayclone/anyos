//! Context-switch tests with private queues. No live thread is switched out.

use super::*;
use crate::kunit::TestContext;

fn insert(sched: &mut Scheduler, thread: ThreadBox) -> usize {
    let idx = sched.threads.len();
    let cpu = thread.last_cpu;
    match thread.state.get() {
        ThreadState::Ready => sched.per_cpu[cpu]
            .run_queue
            .enqueue(thread.tid, thread.priority),
        ThreadState::Running => {
            sched.per_cpu[cpu].current_tid = Some(thread.tid);
            sched.per_cpu[cpu].current_idx = Some(idx);
        }
        _ => {}
    }
    sched.threads.push(thread);
    idx
}

pub(crate) fn lone_runnable(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let thread = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
    let idx = insert(&mut sched, thread);
    let mut rejected = None;
    ctx.expect_true(
        (0..1000).all(|_| {
            sched
                .select_for_switch(0, Some(idx), &mut rejected, ScheduleSource::Voluntary)
                .is_none()
        }),
        "consecutive yields do not request a replacement",
    );
    ctx.expect_true(
        sched.threads[idx].state == ThreadState::Running,
        "still running",
    );
    ctx.expect_true(sched.context_saved(idx), "no pending assembly save");
    ctx.expect_true(
        sched.per_cpu[0].run_queue.is_empty(),
        "never queued the current thread",
    );
    ctx.expect_true(rejected.is_none(), "no rejected candidates");
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn contended_ipi(ctx: &mut TestContext) {
    let guard = SCHEDULER.lock();
    let cpu = get_cpu_id();
    let sample = || {
        (
            per_cpu_total_ticks(cpu),
            per_cpu_idle_ticks(cpu),
            PER_CPU_CONTENDED_BUSY[cpu].load(Ordering::Relaxed),
        )
    };
    let before = sample();
    // Force the try_lock failure path, as if another CPU held the lock.
    for _ in 0..32 {
        schedule_from_ipi();
    }
    let after = sample();
    let inside = PER_CPU_IN_SCHEDULER[cpu].load(Ordering::Acquire);
    drop(guard);
    ctx.expect_true(before == after, "wake IPIs never invent timer ticks");
    ctx.expect_false(inside, "failed try_lock clears the reentry flag");
}

pub(crate) fn early_wake(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let thread = kunit_make_movable_user_thread(ThreadState::Running, 0, 1);
    let tid = thread.tid;
    let idx = insert(&mut sched, thread);
    sched.threads[idx].state.set(ThreadState::Blocked);
    sched.threads[idx].context.save_complete = 0;
    sched.wake_thread_inner(tid);
    ctx.expect_eq(
        sched.per_cpu[0].run_queue.count_tid(tid),
        1usize,
        "wake on owner",
    );
    ctx.expect_true(
        sched.pick_from_queue(0, 1).is_none(),
        "live stack cannot migrate",
    );
    let next = sched.select_for_switch(0, Some(idx), &mut None, ScheduleSource::Voluntary);
    ctx.expect_true(next.is_none(), "no switch on early wake");
    ctx.expect_true(
        sched.threads[idx].state == ThreadState::Running,
        "wake consumed",
    );
    ctx.expect_eq(
        kunit_count_tid_in_runqueues(&sched, tid),
        0usize,
        "no duplicate",
    );
}

pub(crate) fn skip_incomplete(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let mut high = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    high.context.save_complete = 0;
    high.priority = 127;
    let high_tid = high.tid;
    let idx = insert(&mut sched, high);
    let low = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    let low_tid = low.tid;
    insert(&mut sched, low);
    ctx.expect_true(
        sched.pick_eligible(0) == Some(low_tid),
        "other priority can progress",
    );
    ctx.expect_true(sched.pick_eligible(0).is_none(), "high still unsaved");
    sched.threads[idx].context.save_complete = 1;
    ctx.expect_true(
        sched.pick_eligible(0) == Some(high_tid),
        "high eligible after save",
    );
    ctx.expect_true(
        sched.per_cpu[0].run_queue.is_empty(),
        "queue bitmap cleared",
    );
}

pub(crate) fn cooperative_group_retirement(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let pd = crate::memory::address::PhysAddr::new(0x41000);
    let mut sibling = |state, cpu, shared| {
        let mut t = kunit_make_pinned_user_thread(state, cpu, cpu);
        t.page_directory = Some(pd);
        t.pd_shared = shared;
        t.parent_tid = 123;
        insert(&mut sched, t)
    };
    let owner = sibling(ThreadState::Running, 0, true);
    let last = MAX_CPUS - 1;
    let leader = sibling(ThreadState::Running, last, false);
    let sleeper = sibling(ThreadState::Blocked, 0, true);
    let stopped = sibling(ThreadState::Stopped, 0, true);
    let owner_tid = sched.threads[owner].tid;
    let leader_tid = sched.threads[leader].tid;
    ctx.expect_eq(
        sched.last_pd_to_retire(owner),
        None,
        "normal pthread exit leaves the group alive",
    );
    let request = sched.request_linux_retirement(owner_tid, pd, Some(77));
    ctx.expect_true(
        request.is_some_and(|(mask, _)| mask == 1u64 << last),
        "kick the leader running on the highest logical CPU",
    );
    ctx.expect_false(sched.threads[owner].linux_retire_requested, "winner remains live");
    ctx.expect_true(
        sched.threads[leader].state == ThreadState::Running
            && sched.threads[leader].linux_retire_requested
            && sched.threads[leader].exit_code == Some(77)
            && sched.threads[leader].parent_tid == 123,
        "running leader keeps its parent and the winning status",
    );
    for i in [sleeper, stopped] {
        let t = &sched.threads[i];
        ctx.expect_true(
            t.linux_retire_requested && t.page_directory == Some(pd)
                && t.state == ThreadState::Ready && t.parent_tid == 0
                && kunit_count_tid_in_runqueues(&sched, t.tid) == 1,
            "wake the kernel continuation once and keep its PD",
        );
    }
    ctx.expect_true(
        sched.request_linux_retirement(leader_tid, pd, None).is_none()
            && sched.request_linux_retirement(leader_tid, pd, Some(99)).is_none(),
        "competing exec and exit_group cannot also own teardown",
    );
    ctx.expect_eq(sched.threads[leader].exit_code, Some(77), "status preserved");
    ctx.expect_eq(
        sched.last_pd_to_retire(owner),
        Some(pd),
        "only the winner may enqueue the old PD, including on a fault",
    );
    sched.threads[owner].state.set(ThreadState::Terminated);
    ctx.expect_eq(
        sched.last_pd_to_retire(leader),
        None,
        "a late fault or kill cannot enqueue the PD twice",
    );
    ctx.expect_true(pd_still_referenced(&sched, pd), "retiring threads keep the PD alive");
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_job_retirement(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let pd = crate::memory::address::PhysAddr::new(0x43000);
    let mut add = |state, shared| {
        let mut t = kunit_make_pinned_user_thread(state, 0, 0);
        t.abi = crate::task::abi::AbiPersonality::WindowsI386;
        t.page_directory = Some(pd);
        t.pd_shared = shared;
        t.parent_tid = 123;
        insert(&mut sched, t)
    };
    let leader = add(ThreadState::Blocked, false);
    let worker = add(ThreadState::Running, true);
    let tid = sched.threads[leader].tid;
    ctx.expect_true(
        sched.request_windows_exit(leader, 73).is_some_and(|(mask, _)| mask == 1),
        "notify the running worker",
    );
    ctx.expect_true(
        sched.request_windows_exit(leader, 99) == Some((0, 0)),
        "duplicate job termination cannot replace the winning exit",
    );
    let t = &sched.threads[leader];
    ctx.expect_true(
        t.state == ThreadState::Ready && t.retirement_requested()
            && t.exit_code == Some(73) && t.parent_tid == 123 && t.page_directory == Some(pd)
            && kunit_count_tid_in_runqueues(&sched, tid) == 1,
        "resume the leader once to release any descriptor and writeback guards",
    );
    ctx.expect_true(
        sched.threads[worker].linux_retire_requested
            && sched.last_pd_to_retire(worker).is_none()
            && sched.last_pd_to_retire(leader) == Some(pd),
        "the PE leader remains responsible for final PD teardown",
    );
    ctx.expect_true(
        sched.request_linux_retirement(tid, pd, Some(99)).is_none(),
        "a racing ExitProcess cannot reassign ownership",
    );
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn linux_cascade_unwinds(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let mut add = |state, linux: bool, pd, parent| {
        let mut t = kunit_make_pinned_user_thread(state, 0, 0);
        if linux {
            t.abi = crate::task::abi::AbiPersonality::LinuxX86_64;
        }
        t.page_directory = Some(crate::memory::address::PhysAddr::new(pd));
        t.parent_tid = parent;
        let tid = t.tid;
        (insert(&mut sched, t), tid)
    };
    let (root, root_tid) = add(ThreadState::Running, true, 0x45000, 0);
    let (child, child_tid) = add(ThreadState::Blocked, true, 0x46000, root_tid);
    let (native, _) = add(ThreadState::Blocked, false, 0x47000, child_tid);
    ctx.expect_eq(sched.terminate_children(root, 1).count, 2, "both descendants end");
    let t = &sched.threads[child];
    ctx.expect_true(
        t.state == ThreadState::Ready && t.retirement_requested() && t.page_directory.is_some()
            && t.parent_tid == 0 && kunit_count_tid_in_runqueues(&sched, child_tid) == 1,
        "a Linux child runs once more to release its kernel locks",
    );
    ctx.expect_true(
        sched.threads[native].state == ThreadState::Terminated,
        "a native descendant still ends at once",
    );
    ctx.expect_eq(sched.terminate_children(root, 2).count, 0, "a second cascade finds nothing");
}

/// The thread that ends a process may end before it has cleaned up behind it.
pub(crate) fn ended_process_is_freed(ctx: &mut TestContext) {
    use crate::task::cleanup::{Cleanup, Drain};
    let mut sched = Scheduler::new();
    let mut add = |pd, shared| {
        let mut t = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
        t.page_directory = Some(crate::memory::address::PhysAddr::new(pd));
        t.pd_shared = shared;
        insert(&mut sched, t)
    };
    let (worker, other, own) = (add(0x48000, true), add(0x48000, false), add(0x49000, false));
    // The leader still lives while its worker is ended.
    sched.threads[worker].state.set(ThreadState::Terminated);
    ctx.expect_true(sched.detach_ended(worker, false, 7, 1).is_none(), "nothing is left to the caller");
    sched.threads[other].state.set(ThreadState::Terminated);
    sched.threads[other].cleanup.request(Cleanup::Resources);
    ctx.expect_true(sched.detach_ended(other, false, 8, 1).is_none(), "not even the last address space");
    ctx.expect_true(
        sched.detach_ended(own, true, 9, 1).is_some() && !sched.threads[own].cleanup.is_pending(),
        "a thread that ends itself frees its own",
    );
    // The caller is gone. The reaper finds both orders, but not while the
    // thread is still on its processor.
    let tid = |i: usize| sched.threads[i].tid;
    let (first, second) = (tid(worker), tid(other));
    let mut take = |ready| {
        Drain::whole().take_ready_batch(&mut sched.threads, |t| (t.tid, &mut t.cleanup), |_| ready)
    };
    ctx.expect_true(take(false).iter().all(|w| w.is_none()), "it waits for the processor");
    let batch = take(true);
    ctx.expect_true(
        batch[0] == Some((first, Cleanup::Killed { destroy: None, code: 7, abi_tag: 1 })),
        "a worker leaves the address space to the others",
    );
    ctx.expect_true(
        batch[1] == Some((second, Cleanup::Killed { destroy: Some(0x48000), code: 8, abi_tag: 1 })),
        "the last thread hands it over",
    );
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_worker_publication(ctx: &mut TestContext) {
    use crate::task::thread::WorkerStart;
    let mut sched = Scheduler::new();
    let pd = crate::memory::address::PhysAddr::new(0x44000);
    let cpu = get_cpu_id();
    let mut add = |state, start| {
        let mut t = kunit_make_pinned_user_thread(state, cpu, cpu);
        t.abi = crate::task::abi::AbiPersonality::WindowsX86_64;
        t.page_directory = Some(pd);
        t.pd_shared = state == ThreadState::Blocked;
        t.worker_start = start;
        insert(&mut sched, t)
    };
    let leader = add(ThreadState::Running, WorkerStart::Normal);
    let setup = add(ThreadState::Blocked, WorkerStart::Preparing);
    let held = add(ThreadState::Blocked, WorkerStart::PreparingSuspended);
    let resumed = add(ThreadState::Blocked, WorkerStart::PreparingSuspended);
    let early = add(ThreadState::Blocked, WorkerStart::PreparingSuspended);
    let cancelled = add(ThreadState::Blocked, WorkerStart::Preparing);
    let tid = |i: usize| sched.threads[i].tid;
    let (a, b, c, d, e) = (tid(setup), tid(held), tid(resumed), tid(early), tid(cancelled));
    ctx.expect_true(sched.worker_parent_mask(leader, pd).is_some(), "live owner can publish");
    use crate::ipc::signal::{SignalInfo, SIGCONT, SIGSTOP, SIGTSTP};
    sched.finish_worker(b, false);
    for (idx, tid) in [(setup, a), (held, b), (early, d)] {
        for sig in [SIGSTOP, SIGCONT, SIGTSTP, SIGCONT] {
            ctx.expect_true(
                sched.deliver_thread_signal(tid, sig, SignalInfo::empty())
                    && sched.threads[idx].state == ThreadState::Blocked
                    && kunit_count_tid_in_runqueues(&sched, tid) == 0,
                "stop/continue preserves unpublished and CREATE_SUSPENDED workers",
            );
        }
    }
    sched.wake_thread_inner(b);
    ctx.expect_true(sched.threads[held].state == ThreadState::Blocked, "CREATE_SUSPENDED waits for ResumeThread");
    sched.finish_worker(c, false);
    ctx.expect_true(
        sched.suspend(frost::Scope::Thread(c), false).0 == Some(1)
            && sched.suspend(frost::Scope::Thread(c), false).0 == Some(0)
            && kunit_count_tid_in_runqueues(&sched, c) == 1,
        "ResumeThread wakes a published worker only once",
    );
    ctx.expect_true(
        sched.suspend(frost::Scope::Thread(d), false).0 == Some(1)
            && sched.threads[early].state == ThreadState::Blocked,
        "early resume cannot expose unfinished TLS or handles",
    );
    sched.finish_worker(d, false);
    ctx.expect_true(sched.threads[early].state == ThreadState::Ready, "early resume survives publication");
    sched.finish_worker(e, true);
    ctx.expect_true(
        sched.threads[cancelled].retirement_requested() && sched.threads[cancelled].state == ThreadState::Ready,
        "failed setup retires via the trampoline",
    );
    use frost::Scope;
    ctx.expect_true(
        sched.suspend(Scope::Thread(c), true).0 == Some(0)
            && sched.suspend(Scope::Process(pd), true).0.is_some()
            && sched.threads[resumed].suspends == 2
            && sched.threads[held].suspends == 1
            && frost::suspended(&sched.threads[leader]),
        "suspend counts per thread and for the whole process",
    );
    ctx.expect_true(
        sched.suspend(Scope::Process(pd), false).0.is_some()
            && sched.suspend(Scope::Thread(c), false).0 == Some(1)
            && sched.suspend(Scope::Thread(c), false).0 == Some(0)
            && !frost::suspended(&sched.threads[leader])
            && sched.threads[held].worker_start == WorkerStart::Suspended
            && kunit_count_tid_in_runqueues(&sched, c) == 1,
        "resume undoes each suspension and keeps CREATE_SUSPENDED workers",
    );
    sched.request_windows_exit(leader, 73);
    let leader_tid = sched.threads[leader].tid;
    ctx.expect_true(
        sched.deliver_thread_signal(leader_tid, SIGSTOP, SignalInfo::empty())
            && sched.threads[leader].state == ThreadState::Running,
        "SIGSTOP cannot strand the retiring PE leader",
    );
    ctx.expect_true(sched.worker_parent_mask(leader, pd).is_none(), "retiring owner cannot publish more workers");
    ctx.expect_true(
        sched.threads[held].retirement_requested() && sched.threads[held].state == ThreadState::Ready,
        "retire a suspended worker without running its user entry point",
    );
    ctx.expect_true(
        sched.threads[setup].retirement_requested() && sched.threads[setup].state == ThreadState::Blocked,
        "job exit cannot dispatch a partially prepared worker",
    );
    sched.finish_worker(a, false);
    ctx.expect_true(
        sched.threads[setup].state == ThreadState::Ready && kunit_count_tid_in_runqueues(&sched, a) == 1,
        "finish setup before retiring the worker",
    );
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_times_reused_pd(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let pd = crate::memory::address::PhysAddr::new(0x45000);
    let mut add = |generation, created, shared, state| {
        let mut t = kunit_make_pinned_user_thread(state, 0, 0);
        t.abi = crate::task::abi::AbiPersonality::WindowsX86_64;
        t.windows_generation = generation;
        t.pd_shared = shared;
        t.created_ticks = created;
        t.cpu_ticks = 5;
        t.kernel_ticks = 2;
        if state == ThreadState::Terminated {
            t.retiring_pd = Some(pd);
        } else {
            t.page_directory = Some(pd);
        }
        insert(&mut sched, t)
    };
    add(1, 10, false, ThreadState::Terminated);
    add(1, 12, true, ThreadState::Terminated);
    let leader = add(2, 20, false, ThreadState::Running);
    let worker = add(2, 21, true, ThreadState::Ready);
    add(2, 22, true, ThreadState::Terminated);
    ctx.expect_true(
        sample_windows_times(&sched, leader, true) == Some((20, 6, 9))
            && sample_windows_times(&sched, worker, true) == Some((20, 6, 9)),
        "only current generation workers contribute creation time and CPU ticks",
    );
    ctx.expect_true(
        sample_windows_times(&sched, leader, false) == Some((20, 2, 3)),
        "the initial thread and its process have the same timestamp",
    );
}

pub(crate) fn old_pd_after_switch(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let pd = crate::memory::address::PhysAddr::new(0x42000);
    let thread = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let tid = thread.tid;
    let i = insert(&mut sched, thread);
    sched.threads[i].linux_retire_requested = true;
    sched.threads[i].page_directory = Some(pd);
    ctx.expect_true(pd_still_referenced(&sched, pd), "sleeping syscall owns the old PD");
    sched.per_cpu[0].current_tid = Some(tid);
    sched.threads[i].state.set(ThreadState::Terminated);
    sched.threads[i].retiring_pd = Some(pd);
    sched.threads[i].page_directory = None;
    ctx.expect_true(pd_still_referenced(&sched, pd), "current until switch");
    sched.threads[i].context.save_complete = 0;
    sched.per_cpu[0].current_tid = Some(sched.idle_tid[0]);
    ctx.expect_true(pd_still_referenced(&sched, pd), "still switching CR3");
    sched.threads[i].context.save_complete = 1;
    ctx.expect_false(pd_still_referenced(&sched, pd), "after CR3 and stack switch");
}

pub(crate) fn resume_during_switch(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let thread = kunit_make_movable_user_thread(ThreadState::Running, 0, 1);
    let tid = thread.tid;
    let idx = insert(&mut sched, thread);
    sched.threads[idx].state.set(ThreadState::Stopped);
    sched.resume_stopped_thread(idx);
    ctx.expect_true(
        sched.threads[idx].state == ThreadState::Running,
        "still on CPU",
    );
    ctx.expect_eq(
        kunit_count_tid_in_runqueues(&sched, tid),
        0usize,
        "no queued copy",
    );

    // The CPU has now committed to switching out. Until assembly finishes
    // saving, the resumed thread must wait on its owner's queue.
    sched.threads[idx].state.set(ThreadState::Stopped);
    let replacement = sched.select_for_switch(0, Some(idx), &mut None, ScheduleSource::Voluntary);
    ctx.expect_true(replacement.is_none(), "stop requires idle");
    sched.per_cpu[0].current_tid = Some(sched.idle_tid[0]);
    sched.resume_stopped_thread(idx);
    ctx.expect_eq(
        sched.per_cpu[0].run_queue.count_tid(tid),
        1usize,
        "queued on owner",
    );
    ctx.expect_true(sched.pick_next(0).is_none(), "unsaved during switch");
    sched.threads[idx].context.save_complete = 1;
    ctx.expect_true(sched.pick_eligible(0) == Some(tid), "ready after switch");
}

pub(crate) fn steal_past_pinned(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let pinned = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    let first = pinned.tid;
    insert(&mut sched, pinned);
    let other = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    let second = other.tid;
    insert(&mut sched, other);
    let movable = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    let tid = movable.tid;
    insert(&mut sched, movable);
    ctx.expect_true(
        sched.pick_from_queue(0, 1) == Some(tid),
        "steal movable work",
    );
    ctx.expect_true(
        sched.pick_eligible(0) == Some(first),
        "first pinned entry stays first",
    );
    ctx.expect_true(
        sched.pick_eligible(0) == Some(second),
        "second pinned entry retained",
    );
}

pub(crate) fn reject_before_switch(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let current = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
    let idx = insert(&mut sched, current);
    let mut bad = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    bad.context.checksum ^= 1;
    let candidate = insert(&mut sched, bad);
    let mut rejected = None;
    let next = sched.select_for_switch(0, Some(idx), &mut rejected, ScheduleSource::Voluntary);
    ctx.expect_true(next.is_none(), "never switch into damaged context");
    ctx.expect_true(
        rejected.is_some_and(|r| r.reason == "CHECKSUM_FAIL"),
        "diagnostic retained",
    );
    ctx.expect_true(
        sched.threads[candidate].state == ThreadState::Terminated,
        "candidate retired",
    );
    ctx.expect_true(
        sched.threads[idx].state == ThreadState::Running,
        "current stack stays active",
    );
    ctx.expect_true(
        sched.per_cpu[0].run_queue.is_empty(),
        "no live stack queued",
    );
}

pub(crate) fn numa_tiebreak(ctx: &mut TestContext) {
    let pick = |start, loads: [usize; 4], distances: [u8; 4]| {
        Scheduler::by_load_and_distance(4, start, |cpu| loads[cpu], |cpu| distances[cpu].into())
    };
    ctx.expect_eq(pick(0, [0; 4], [25, 20, 0, 0]), 2, "local idle wins");
    ctx.expect_eq(pick(3, [0; 4], [25, 20, 0, 0]), 3, "ties rotate locally");
    ctx.expect_eq(pick(0, [0, 0, 2, 2], [25, 20, 0, 0]), 1, "nearest idle wins");
    ctx.expect_eq(pick(0, [2, 1, 2, 2], [25, 20, 0, 0]), 1, "load first");
    ctx.expect_eq(pick(3, [1, 1, 1, 2], [0; 4]), 0, "UMA tie wraps around");
}

pub(crate) fn explicit_peer_yield(ctx: &mut TestContext) {
    for source in [
        ScheduleSource::PeerYield,
        ScheduleSource::Voluntary,
        ScheduleSource::Timer,
    ] {
        let mut sched = Scheduler::new();
        let normal = crate::task::abi::NORMAL_USER_PRIORITY;
        let mut thread = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
        thread.priority = normal + 1;
        let tid = thread.tid;
        let idx = insert(&mut sched, thread);
        let mut other = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
        other.priority = normal + 1;
        let peer = insert(&mut sched, other);
        let mut dependency = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
        dependency.priority = normal;
        let ready = dependency.tid;
        insert(&mut sched, dependency);
        let selected = sched.select_for_switch(0, Some(idx), &mut None, source);
        ctx.expect_true(selected == Some(peer), "first handoff respects priority");
        sched.threads[idx].context.save_complete = 1;
        ctx.expect_true(sched.threads[idx].priority == normal + 1, "priority retained");
        let expected = if source == ScheduleSource::PeerYield {
            ready
        } else {
            tid
        };
        ctx.expect_true(
            sched.pick_eligible(0) == Some(expected),
            "only explicit peer yield defers the elevated worker",
        );
    }
}

/// What a yield reads without the lock follows every change of the queue.
pub(crate) fn published_queue(ctx: &mut TestContext) {
    static QUEUED: AtomicU32 = AtomicU32::new(9);
    let queued = || QUEUED.load(Ordering::Acquire);
    let mut queue = RunQueue::new();
    queue.enqueue(1, 100);
    queue.publish(&QUEUED);
    ctx.expect_eq(queued(), 1, "work from before is counted");
    queue.enqueue(2, 100);
    queue.enqueue_wake(3, 100, true);
    queue.enqueue(2, 50);
    ctx.expect_eq(queued(), 3, "a second wake adds nothing");
    let (priority, offset, _) = queue.find_candidate(Some).unwrap();
    queue.take_candidate(priority, offset);
    ctx.expect_eq(queued(), 2, "taken");
    queue.retain(|tid| tid == 2);
    ctx.expect_eq(queued(), 1, "ended");
    queue.remove(2);
    ctx.expect_eq(queued(), 0, "nobody waits");
    ctx.expect_eq(queue.total_count(), 0, "same as under the lock");
}

pub(crate) fn background_turn(ctx: &mut TestContext) {
    // Two busy normal threads and a background thread, which may hold what
    // one of them waits for.
    let mut queue = RunQueue::new();
    let normal = crate::task::abi::NORMAL_USER_PRIORITY;
    let mut turns = |queue: &mut RunQueue, wanted: u32| {
        (0..1000).filter(|_| {
            let (priority, offset, tid) = queue.find_candidate(Some).unwrap();
            queue.take_candidate(priority, offset);
            queue.record_dispatch(priority);
            queue.enqueue(tid, priority as u8);
            tid == wanted
        }).count()
    };
    queue.enqueue(1, normal);
    queue.enqueue(2, normal);
    queue.enqueue(3, 50);
    let background = turns(&mut queue, 3);
    ctx.expect_true((8..=20).contains(&background), "background work gets a small, steady share");
    queue.enqueue(4, 20);
    queue.remove(3);
    ctx.expect_true(turns(&mut queue, 4) >= 8, "at every level below normal");
    queue.enqueue(5, 110);
    let urgent = turns(&mut queue, 5);
    ctx.expect_true((980..1000).contains(&urgent), "urgent work comes first, but waiting work gets a rare turn");
    for tid in [1, 2, 4] {
        queue.remove(tid);
    }
    ctx.expect_eq(turns(&mut queue, 5), 1000, "urgent work alone keeps every turn");
}

pub(crate) fn busy_user_handoff(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return;
    }
    let pd = crate::memory::address::PhysAddr::new(0x41000);
    let mut thread = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
    thread.page_directory = Some(pd);
    thread.priority = 101;
    thread.cpu_mask = 3;
    thread.cpu_ticks = 20;
    let running = insert(&mut sched, thread);
    let mut peer = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    peer.priority = 100;
    peer.page_directory = Some(pd);
    let waiting = insert(&mut sched, peer);
    ctx.expect_true(sched.user_handoff_target(0, running).is_none(), "transient wake stays local");
    sched.threads[waiting].cpu_ticks = 3;
    ctx.expect_true(sched.user_handoff_target(0, running) == Some(1), "busy user can leave a sibling the CPU");
    ctx.expect_true(sched.pick_from_queue(0, 1).is_none(), "queued continuation cannot move");
    sched.threads[running].cpu_mask = 1;
    ctx.expect_true(sched.user_handoff_target(0, running).is_none(), "single-CPU mask is binding");
    sched.threads[running].cpu_mask = 3;
    sched.threads[waiting].page_directory = None;
    ctx.expect_true(sched.user_handoff_target(0, running).is_none(), "unrelated task cannot trigger a handoff");
    sched.threads[waiting].page_directory = Some(pd);
    insert(&mut sched, kunit_make_pinned_user_thread(ThreadState::Running, 1, 1));
    ctx.expect_true(sched.user_handoff_target(0, running).is_none(), "busy target is ineligible");
    sched.threads[running].cpu_mask = 2;
    ctx.expect_true(sched.user_handoff_target(0, running) == Some(1), "mandatory migration takes precedence");
}

/// The same for a thread that never ran.
pub(crate) fn stranded_start(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let mut thread = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    thread.is_user = false;
    let priority = thread.priority;
    let tid = sched.add_thread(thread);
    let idx = sched.threads.len() - 1;
    // As if it had been given to the second CPU. The tests run on one.
    sched.remove_from_all_queues(tid);
    sched.threads[idx].last_cpu = 1;
    sched.threads[idx].affinity_cpu = 1;
    sched.per_cpu[1].run_queue.enqueue(tid, priority);
    // Far from the limit, so that a slow computer changes nothing
    sched.evacuate(1, 10_000, false);
    ctx.expect_true(sched.per_cpu[1].run_queue.contains(tid), "it has not waited long yet");
    sched.threads[idx].woken_at = sched.threads[idx].woken_at.map(|at| at.wrapping_sub(50));
    sched.evacuate(1, 10, false);
    rescue::MOVED.store(0, Ordering::Relaxed);
    rescue::LEFT.store(0, Ordering::Relaxed);
    ctx.expect_false(sched.per_cpu[1].run_queue.contains(tid), "a new thread leaves it as well");
    ctx.expect_eq(kunit_count_tid_in_runqueues(&sched, tid), 1usize, "queued once");
    ctx.expect_true(sched.threads[idx].last_cpu != 1, "its new CPU owns it");
}

/// Work beside a CPU that does not wake up goes on elsewhere, but never a
/// thread that was interrupted inside the kernel.
pub(crate) fn stranded_work(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let long_ago = Some(crate::arch::hal::timer_current_ticks().wrapping_sub(50));
    let mut parked = kunit_make_pinned_user_thread(ThreadState::Ready, 1, 1);
    parked.woken_at = long_ago;
    let parked_tid = parked.tid;
    let idx = insert(&mut sched, parked);
    let interrupted = kunit_make_pinned_user_thread(ThreadState::Ready, 1, 1);
    let interrupted_tid = interrupted.tid;
    insert(&mut sched, interrupted);
    let mut unsaved = kunit_make_pinned_user_thread(ThreadState::Ready, 1, 1);
    unsaved.woken_at = long_ago;
    unsaved.context.save_complete = 0;
    let unsaved_tid = unsaved.tid;
    insert(&mut sched, unsaved);
    sched.evacuate(1, 10, false);
    rescue::MOVED.store(0, Ordering::Relaxed);
    rescue::LEFT.store(0, Ordering::Relaxed);
    ctx.expect_false(sched.per_cpu[1].run_queue.contains(parked_tid), "parked thread left");
    ctx.expect_eq(kunit_count_tid_in_runqueues(&sched, parked_tid), 1usize, "queued once");
    ctx.expect_true(sched.threads[idx].last_cpu != 1, "its new CPU owns it");
    ctx.expect_true(sched.per_cpu[1].run_queue.contains(interrupted_tid), "interrupted kernel work stays");
    ctx.expect_true(sched.per_cpu[1].run_queue.contains(unsaved_tid), "unsaved context stays");

    rescue::MOVED.store(0, Ordering::Relaxed);
    rescue::LEFT.store(0, Ordering::Relaxed);

    // The same behind a busy CPU, but only towards one with less to do.
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return;
    }
    let mut waiting = [0u32; 3];
    for tid in &mut waiting {
        let mut parked = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
        parked.cpu_mask = 3;
        parked.woken_at = long_ago;
        *tid = parked.tid;
        insert(&mut sched, parked);
    }
    let queued = |sched: &Scheduler, cpu: usize| {
        waiting.iter().filter(|&&tid| sched.per_cpu[cpu].run_queue.contains(tid)).count()
    };
    sched.evacuate(0, 100, true);
    ctx.expect_eq(queued(&sched, 0), 3usize, "a short wait is no reason");
    sched.evacuate(0, 10, true);
    ctx.expect_eq(queued(&sched, 1), 1usize, "one goes to the CPU without work");
    ctx.expect_eq(queued(&sched, 0), 2usize, "the others stay, both have enough to do");
    ctx.expect_eq(rescue::MOVED.load(Ordering::Relaxed), 0u32, "relief is not reported as a broken CPU");
}

pub(crate) fn control_of_others(ctx: &mut TestContext) {
    use crate::task::restriction::{Restriction, ADMINISTRATORS, FULL};
    let mut sched = Scheduler::new();
    let mut add = |uid: u16, space: u64, parent: u32| {
        let mut t = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
        t.uid = uid;
        t.is_user = space != 0;
        t.parent_tid = parent;
        t.page_directory = (space != 0).then(|| crate::memory::address::PhysAddr::new(space));
        let tid = t.tid;
        insert(&mut sched, t);
        tid
    };
    let root = add(0, 0x1000, 0);
    let user = add(1000, 0x2000, root);
    let own = add(1000, 0x3000, 0);
    let other = add(1001, 0x4000, 0);
    let raised = add(0, 0x5000, user);
    let below = add(0, 0x6000, raised);
    let helper = add(0, 0x2000, 0);
    let limited = add(0, 0x7000, 0);
    let kernel = add(1000, 0, 0);
    let service = add(1000, 0x8000, 0);
    let at = |s: &Scheduler, tid| s.find_idx(tid).unwrap();
    let idx = at(&sched, limited);
    let plain = Restriction::new(ADMINISTRATORS, None, FULL);
    sched.threads[idx].limits.process = plain;
    sched.threads[idx].limits.current = plain;
    // A service of root that acts for the user at the moment
    let idx = at(&sched, service);
    sched.threads[idx].limits.home = Some((0, 0));
    let may = |from, to| sched.may_control(at(&sched, from), at(&sched, to));
    ctx.expect_true(may(root, other) && may(root, limited), "root controls everything");
    ctx.expect_true(may(user, own), "programs of the same user");
    ctx.expect_false(may(user, other), "not those of another user");
    ctx.expect_false(may(user, root), "and not a service of root, even its parent");
    ctx.expect_true(may(user, raised) && may(user, below), "what it started, with more rights too");
    ctx.expect_true(may(user, helper), "threads of its own process");
    ctx.expect_false(may(limited, root) || may(limited, own), "root without its rights is no root");
    ctx.expect_false(may(user, kernel), "no thread of the kernel");
    ctx.expect_false(may(user, service), "no service that acts for the user");
    ctx.expect_true(may(root, service), "root controls it");
    let debug = |from, to| sched.may_debug(at(&sched, from), at(&sched, to));
    ctx.expect_true(debug(user, own) && debug(root, own), "programs of the same user can be debugged");
    ctx.expect_false(debug(user, other) || debug(user, service), "not those of others, nor such a service");
    ctx.expect_true(debug(root, service), "root may debug it");
    // Such as the program that takes pictures of the screen
    let idx = at(&sched, own);
    sched.threads[idx].system_image = 22;
    let debug = |from, to| sched.may_debug(at(&sched, from), at(&sched, to));
    ctx.expect_false(debug(user, own), "no program of the system with rights of its own");
    ctx.expect_true(debug(root, own), "root may debug that too");
    sched.threads[idx].abi = crate::task::abi::AbiPersonality::LinuxX86_64;
    let debug = |from, to| sched.may_debug(at(&sched, from), at(&sched, to));
    ctx.expect_true(debug(user, own), "a Linux program that a tool of LXE started");
    sched.threads[idx].system_image = 0;
    let debug = |from, to| sched.may_debug(at(&sched, from), at(&sched, to));
    ctx.expect_false(debug(limited, own) || debug(limited, service), "root without its rights may not");
}

pub(crate) fn linux_services_go_on(ctx: &mut TestContext) {
    let mut sched = Scheduler::new();
    let mut add = |linux: bool, space: u64, parent: u32, sid: u32, detached: bool| {
        let mut t = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
        if linux {
            t.abi = crate::task::abi::AbiPersonality::LinuxX86_64;
        }
        t.page_directory = Some(crate::memory::address::PhysAddr::new(space));
        t.parent_tid = parent;
        t.linux_job.sid = sid;
        t.linux_job.detached = detached;
        let tid = t.tid;
        insert(&mut sched, t);
        tid
    };
    let starter = add(false, 0x51000, 0, 0, false);
    let command = add(true, 0x52000, starter, 5, false);
    let service = add(true, 0x53000, command, 6, true);
    let worker = add(true, 0x54000, service, 7, true);
    let background = add(true, 0x55000, command, 5, false);
    let at = |s: &Scheduler, tid| s.find_idx(tid).unwrap();
    let idx = at(&sched, command);
    sched.hand_over_services(idx);
    ctx.expect_eq(sched.threads[at(&sched, service)].parent_tid, command, "only if the starter wants it");
    ctx.expect_eq(sched.release_services(starter), 0, "nothing left behind so far");
    sched.hand_over_services(idx);
    ctx.expect_eq(sched.terminate_children(idx, 1).count, 0, "the command ends alone");
    ctx.expect_eq(sched.release_services(starter), 1, "one is still in the session of the command");
    ctx.expect_true(
        sched.threads[at(&sched, service)].parent_tid == 0 && sched.threads[at(&sched, worker)].parent_tid == service,
        "the service goes on and keeps its helpers",
    );
    let idx = at(&sched, starter);
    // The command is still in the list, as nothing has collected it here.
    ctx.expect_eq(sched.terminate_children(idx, 2).count, 2, "the other one ends with the starter");
    ctx.expect_true(sched.threads[at(&sched, background)].retirement_requested(), "it is the job in the background");
}
