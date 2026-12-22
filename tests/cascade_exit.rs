//! rustc --edition 2021 --test tests/cascade_exit.rs -o build/cascade_exit && build/cascade_exit
//! Run the kernel's cascade, run-queue filtering and cleanup drain on the host.
//! The CPU and waiter fixtures replace the IPI and context switch machinery.
#![allow(dead_code)]
extern crate alloc;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

mod arch {
    pub mod hal {
        pub const MAX_CPUS: usize = 64;
    }
}
#[path = "../kernel/src/task/cleanup.rs"]
mod cleanup;
mod task {
    pub(crate) use super::cleanup;
}
#[path = "../kernel/src/task/scheduler/cascade.rs"]
mod cascade;
#[path = "../kernel/src/task/scheduler/run_queue.rs"]
mod run_queue;
use cleanup::{Cleanup, Drain, PendingCleanup, Retirement};
use run_queue::RunQueue;

struct Counting;
thread_local! { static ALLOCS: Cell<usize> = const { Cell::new(0) }; }
#[global_allocator]
static COUNTING: Counting = Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        ALLOCS.set(ALLOCS.get() + 1);
        unsafe { System.dealloc(ptr, layout) }
    }
}

const NUM_PRIORITIES: usize = 128;
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum ThreadState {
    #[default]
    Ready,
    Terminated,
}
impl PartialEq<ThreadState> for Cell<ThreadState> {
    fn eq(&self, rhs: &ThreadState) -> bool {
        self.get() == *rhs
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct PhysAddr(u64);
impl PhysAddr {
    fn as_u64(self) -> u64 {
        self.0
    }
}
#[derive(Default)]
struct Thread {
    tid: u32,
    parent_tid: u32,
    state: Cell<ThreadState>,
    is_idle: bool,
    linux: bool,
    linux_retire_requested: bool,
    exit_waiter_tid: Option<u32>,
    exit_code: Option<u32>,
    terminated_at_tick: Option<u32>,
    retain_exit_status: bool,
    page_directory: Option<PhysAddr>,
    retiring_pd: Option<PhysAddr>,
    fd_table_released: bool,
    cascade: cascade::Link,
    cleanup: PendingCleanup,
}
impl Thread {
    fn retirement_requested(&self) -> bool {
        self.linux_retire_requested
    }
}
type ThreadBox = Box<Thread>;
fn record(tid: u32, parent_tid: u32, pd: u64) -> ThreadBox {
    Box::new(Thread {
        tid,
        parent_tid,
        page_directory: (pd != 0).then_some(PhysAddr(pd)),
        retain_exit_status: true,
        ..Thread::default()
    })
}
struct Cpu {
    current_tid: Option<u32>,
    run_queue: RunQueue,
}
struct Scheduler {
    threads: Vec<ThreadBox>,
    per_cpu: Vec<Cpu>,
    woken: Option<u32>,
}
impl Scheduler {
    fn new(threads: Vec<ThreadBox>) -> Self {
        Self {
            threads,
            woken: None,
            per_cpu: (0..64)
                .map(|_| Cpu {
                    current_tid: None,
                    run_queue: RunQueue::new(),
                })
                .collect(),
        }
    }
    fn is_idle_tid(&self, tid: u32) -> bool {
        tid == u32::MAX
    }
    fn unwind_linux_child(&mut self, _root: usize, i: usize, kicks: &mut u64) -> bool {
        let child = &mut self.threads[i];
        if !child.linux || child.state.get() == ThreadState::Terminated {
            return false;
        }
        child.linux_retire_requested = true;
        child.parent_tid = 0;
        *kicks |= 1 << 5;
        true
    }
    fn wake_thread_inner(&mut self, tid: u32) -> Option<usize> {
        assert_eq!(self.woken.replace(tid), None);
        Some(32)
    }
    fn exit(&mut self, root: usize) -> cascade::ChildExits {
        let n = ALLOCS.get();
        let killed = self.terminate_children(root, 77);
        assert_eq!(ALLOCS.get(), n, "heap activity during cascade");
        killed
    }
    fn collect(&mut self, busy: Option<u32>) -> Vec<(u32, Cleanup)> {
        let mut jobs = Vec::new();
        if let Some(mut drain) = Drain::begin() {
            while !drain.done() {
                let n = ALLOCS.get();
                let batch = drain.take_ready_batch(
                    &mut self.threads,
                    |t| (t.tid, &mut t.cleanup),
                    |t| Some(t.tid) != busy,
                );
                assert_eq!(ALLOCS.get(), n, "heap activity during extraction");
                jobs.extend(batch.into_iter().flatten());
            }
        }
        jobs
    }
}

#[test]
fn terminate_descendants_without_heap_or_stack_growth() {
    // Reverse-order deep chains and wide trees both exceed the old bounds.
    const N: u32 = 16_384;
    for deep in [true, false] {
        let mut s = Scheduler::new(
            (1..=N)
                .rev()
                .map(|tid| {
                    let parent = if deep || tid == 1 { tid - 1 } else { 1 };
                    record(tid, parent, (tid as u64) << 12)
                })
                .collect(),
        );
        for i in 0..s.threads.len() {
            let tid = s.threads[i].tid;
            s.per_cpu[i % 64].run_queue.enqueue(tid, (tid % 128) as u8);
        }
        let root = s.threads.len() - 1;
        s.per_cpu[63].current_tid = Some(2);
        let exits = s.exit(root);
        assert_eq!(exits.count, N as usize - 1);
        assert_eq!(exits.kicks, 1 << 63);
        assert_eq!(s.exit(root).count, 0);
        assert_eq!(
            s.per_cpu
                .iter()
                .map(|cpu| cpu.run_queue.total_count())
                .sum::<usize>(),
            1
        );
        assert_eq!(s.per_cpu[63].run_queue.find_candidate(Some).unwrap().2, 1);
        let jobs = s.collect(Some(2));
        assert_eq!(jobs.len(), N as usize - 2);
        for (i, (tid, work)) in jobs.into_iter().enumerate() {
            assert_eq!(tid, N - i as u32);
            assert_eq!(
                work,
                Cleanup::Cascade {
                    destroy: Some((tid as u64) << 12)
                }
            );
            let child = &s.threads[i];
            assert_eq!(child.parent_tid, 0);
            assert_eq!(child.exit_code, Some(9));
            assert_eq!(child.terminated_at_tick, Some(77));
            assert!(!child.retain_exit_status);
            assert!(child.page_directory.is_none());
            assert_eq!(child.retiring_pd, Some(PhysAddr((tid as u64) << 12)));
        }
        assert!(s.threads[root - 1].cleanup.is_pending());
        assert_eq!(
            s.collect(None),
            [(
                2,
                Cleanup::Cascade {
                    destroy: Some(2 << 12)
                }
            )]
        );
        assert!(s.collect(None).is_empty());
    }
    check_lifetimes();
}

fn check_lifetimes() {
    let mut s = Scheduler::new(vec![
        record(1, 0, 0x1000),
        record(2, 1, 0x1000),
        record(3, 2, 0x2000),
        record(4, 3, 0x2000),
        record(5, 1, 0x3000),
        record(6, 0, 0x3000),
        record(7, 8, 0),
        record(8, 7, 0),
        record(9, 1, 0),
        record(10, 9, 0),
        record(u32::MAX, 1, 0),
        record(12, u32::MAX, 0),
        record(13, 1, 0),
        record(14, 13, 0),
        record(15, 1, 0),
        record(16, 1, 0),
    ]);
    s.threads[8].linux_retire_requested = true;
    s.threads[12].is_idle = true;
    s.threads[1].fd_table_released = true; // Interrupted halfway through self-cleanup.
    s.threads[1].exit_waiter_tid = Some(1);
    s.threads[2].exit_waiter_tid = Some(2);
    s.threads[3].exit_waiter_tid = Some(6);
    let queue = &mut s.per_cpu[32].run_queue;
    for tid in [2, 6, 5, 8, 3, 7] {
        queue.enqueue(tid, 127);
    }
    // Previously consumed status, and a pending independent recovery.
    let old = &mut s.threads[14];
    old.fd_table_released = true;
    old.state.set(ThreadState::Terminated);
    old.retiring_pd = Some(PhysAddr(0x4000));
    let ticket = Retirement::begin(63, 0x5000);
    let work = Cleanup::Exit {
        code: 139,
        abi_tag: 1,
        retire: Some(ticket),
    };
    let fault = &mut s.threads[15];
    fault.state.set(ThreadState::Terminated);
    fault.exit_code = Some(139);
    fault.cleanup.request(work);

    let exits = s.exit(0);
    assert_eq!(exits.count, 6);
    assert_eq!(exits.kicks, 1 << 32);
    assert_eq!(s.woken, Some(6));
    let queue = &mut s.per_cpu[32].run_queue;
    for expected in [6, 8, 7] {
        let (p, offset, _) = queue.find_candidate(Some).unwrap();
        assert_eq!(queue.take_candidate(p, offset), Some(expected));
    }
    assert!(queue.is_empty());
    assert_eq!(s.threads[14].exit_code, None);
    assert_eq!(s.threads[14].retiring_pd, Some(PhysAddr(0x4000)));
    assert_eq!(s.threads[15].exit_code, Some(139));
    for t in &s.threads[5..14] {
        assert_eq!(t.state.get(), ThreadState::Ready);
        assert!(t.retain_exit_status);
    }
    assert_eq!(
        s.collect(None),
        [
            (2, Cleanup::Cascade { destroy: None }), // shared with parent
            (
                3,
                Cleanup::Cascade {
                    destroy: Some(0x2000)
                }
            ),
            (4, Cleanup::Cascade { destroy: None }), // second owner
            (5, Cleanup::Cascade { destroy: None }), // detached survivor
        ]
    );
    ticket.switched();
    assert_eq!(s.collect(None), [(16, work)]);
    // No stale links after another exit and a reaper-style reordering.
    s.threads.swap(5, 7);
    s.threads[6].parent_tid = 6;
    assert_eq!(s.exit(7).count, 2);
    assert_eq!(s.collect(None).len(), 2);
}

#[test]
fn linux_children_leave_the_kernel_before_they_end() {
    // 3 may hold a filesystem lock. Its native child 4 must not survive.
    let mut s = Scheduler::new(vec![
        record(1, 0, 0x1000),
        record(2, 1, 0x2000),
        record(3, 2, 0x3000),
        record(4, 3, 0x4000),
        record(5, 1, 0x5000),
    ]);
    s.threads[2].linux = true;
    s.threads[4].linux = true;
    s.threads[4].state.set(ThreadState::Terminated);
    for tid in [2, 3, 4] {
        s.per_cpu[0].run_queue.enqueue(tid, 100);
    }
    let exits = s.exit(0);
    assert_eq!(exits.count, 4);
    assert_eq!(exits.kicks, 1 << 5);
    let live = &s.threads[2];
    assert_eq!(live.state.get(), ThreadState::Ready);
    assert_eq!(live.page_directory, Some(PhysAddr(0x3000)));
    assert!(live.linux_retire_requested && !live.cleanup.is_pending());
    assert_eq!(s.per_cpu[0].run_queue.total_count(), 1);
    assert_eq!(s.per_cpu[0].run_queue.find_candidate(Some).unwrap().2, 3);
    for i in [1, 3, 4] {
        assert_eq!(s.threads[i].state.get(), ThreadState::Terminated);
        assert!(s.threads[i].page_directory.is_none());
    }
}
