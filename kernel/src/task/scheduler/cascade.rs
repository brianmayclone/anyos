//! Allocation-free descendant discovery under SCHEDULER.
//!
//! The thread array cannot move during an exit. Each record lends a bucket
//! and a chain link for a temporary index over this array. We use it first
//! for parent TIDs, then for page directories. No recursion, heap allocation
//! or fixed limit on tree width or depth is needed for either pass.

use super::{Scheduler, Thread, ThreadBox, ThreadState};
use crate::task::cleanup::Cleanup;

#[derive(Clone, Copy, Default, PartialEq)]
enum Mark {
    #[default]
    Unknown,
    Following,
    Outside,
    Descendant,
    LastOwner,
}

#[derive(Default)]
pub(crate) struct Link {
    // One-based indices. There cannot be more threads than nonzero u32 TIDs.
    head: u32,
    next: u32,
    mark: Mark,
    newly_terminated: bool,
}

fn bucket(key: u64, len: usize) -> usize {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize % len
}

fn insert(threads: &mut [ThreadBox], i: usize, key: u64) {
    let b = bucket(key, threads.len());
    let old_head = threads[b].cascade.head;
    threads[b].cascade.head = (i + 1) as u32;
    threads[i].cascade.next = old_head;
}

fn lookup(threads: &[ThreadBox], key: u64, matches: impl Fn(&Thread) -> bool) -> Option<usize> {
    let mut link = threads[bucket(key, threads.len())].cascade.head;
    while link != 0 {
        let i = link as usize - 1;
        if matches(&threads[i]) {
            return Some(i);
        }
        link = threads[i].cascade.next;
    }
    None
}

fn by_tid(threads: &[ThreadBox], tid: u32) -> Option<usize> {
    if tid == 0 {
        return None;
    }
    lookup(threads, tid as u64, |t| t.tid == tid)
}

/// Follow an unresolved path once to determine its destination, then
/// label the whole path. Following a node twice denotes an unrelated cycle.
fn mark_path(threads: &mut [ThreadBox], start: usize) {
    let mut current = Some(start);
    let result = loop {
        let Some(i) = current else {
            break Mark::Outside;
        };
        match threads[i].cascade.mark {
            Mark::Descendant => break Mark::Descendant,
            Mark::Unknown => threads[i].cascade.mark = Mark::Following,
            _ => break Mark::Outside,
        }
        current = by_tid(threads, threads[i].parent_tid);
    };
    current = Some(start);
    while let Some(i) = current {
        if threads[i].cascade.mark != Mark::Following {
            break;
        }
        threads[i].cascade.mark = result;
        current = by_tid(threads, threads[i].parent_tid);
    }
}

/// Index survivors first, including the exiting parent. Each remaining
/// address space belongs to exactly one descendant. Leave all page directory
/// pointers intact until the last ownership lookup has completed.
fn mark_pd_owners(threads: &mut [ThreadBox]) {
    for t in threads.iter_mut() {
        t.cascade.head = 0;
    }
    for i in 0..threads.len() {
        let t = &threads[i];
        if t.state != ThreadState::Terminated && !t.linux_retire_requested {
            if let Some(pd) = t.page_directory {
                insert(threads, i, pd.as_u64());
            }
        }
    }
    for i in 0..threads.len() {
        let t = &threads[i];
        if t.cascade.mark != Mark::Descendant {
            continue;
        }
        if let Some(pd) = t.page_directory {
            if lookup(threads, pd.as_u64(), |other| {
                other.page_directory == Some(pd)
            })
            .is_none()
            {
                threads[i].cascade.mark = Mark::LastOwner;
                insert(threads, i, pd.as_u64());
            }
        }
    }
}

#[derive(Default)]
pub(super) struct ChildExits {
    pub count: usize,
    pub kicks: u64,
}

impl Scheduler {
    pub(super) fn terminate_children(&mut self, root: usize, tick: u32) -> ChildExits {
        let parent = self.threads[root].tid;
        let mut result = ChildExits::default();
        if !self.threads.iter().any(|t| t.parent_tid == parent) {
            return result;
        }
        for i in 0..self.threads.len() {
            let t = &self.threads[i];
            let skip = t.is_idle || t.retirement_requested() || self.is_idle_tid(t.tid);
            self.threads[i].cascade = Link {
                mark: if skip { Mark::Outside } else { Mark::Unknown },
                ..Link::default()
            };
        }
        let threads = &mut self.threads;
        for i in 0..threads.len() {
            let tid = threads[i].tid;
            insert(threads, i, tid as u64);
        }
        threads[root].cascade.mark = Mark::Descendant;
        for i in 0..threads.len() {
            if threads[i].cascade.mark == Mark::Unknown {
                mark_path(threads, i);
            }
        }
        threads[root].cascade.mark = Mark::Outside;

        // A live Linux process may hold a filesystem lock inside a system
        // call. It has to leave the kernel before it ends.
        for i in 0..self.threads.len() {
            if self.threads[i].cascade.mark == Mark::Descendant
                && self.unwind_linux_child(root, i, &mut result.kicks)
            {
                self.threads[i].cascade.mark = Mark::Outside;
                result.count += 1;
            }
        }
        let threads = &mut self.threads;

        // Remove whole subtrees in one FIFO-preserving pass over each run
        // queue. Wake external waiters only after marking all descendants.
        for (cpu, state) in self.per_cpu.iter_mut().enumerate() {
            let killed = |tid| {
                by_tid(threads, tid).is_some_and(|i| threads[i].cascade.mark == Mark::Descendant)
            };
            if state.current_tid.is_some_and(killed) {
                result.kicks |= 1u64 << cpu;
            }
            state.run_queue.retain(|tid| !killed(tid));
        }
        for child in threads.iter_mut() {
            if child.cascade.mark != Mark::Descendant {
                continue;
            }
            result.count += 1;
            if child.state != ThreadState::Terminated {
                child.cascade.newly_terminated = true;
                child.state.set(ThreadState::Terminated);
                child.exit_code = Some(9);
                child.terminated_at_tick = Some(tick);
            }
            child.retain_exit_status = false;
            child.parent_tid = 0;
        }
        for i in 0..self.threads.len() {
            if self.threads[i].cascade.mark != Mark::Descendant {
                continue;
            }
            if let Some(waiter) = self.threads[i].exit_waiter_tid.take() {
                if waiter != parent
                    && by_tid(&self.threads, waiter)
                        .is_some_and(|idx| self.threads[idx].cascade.mark != Mark::Descendant)
                {
                    if let Some(cpu) = self.wake_thread_inner(waiter) {
                        result.kicks |= 1u64 << cpu;
                    }
                }
            }
        }
        mark_pd_owners(&mut self.threads);
        for child in &mut self.threads {
            let owner = match child.cascade.mark {
                Mark::Descendant => false,
                Mark::LastOwner => true,
                _ => continue,
            };
            let pd = child.page_directory.take();
            if let Some(pd) = pd {
                child.retiring_pd = Some(pd);
            }
            let destroy = pd.filter(|_| owner).map(|p| p.as_u64());
            // A waitable zombie may already have completed cleanup, or
            // hold its own fault retirement ticket. Preserve both cases.
            // Closing the FD table alone does not finish a live thread's
            // socket and audio cleanup if its own exit was interrupted.
            if child.cascade.newly_terminated || !child.fd_table_released || destroy.is_some() {
                child.cleanup.request(Cleanup::Cascade { destroy });
            }
        }
        result
    }
}
