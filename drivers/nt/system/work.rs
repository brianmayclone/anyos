// SPDX-License-Identifier: MIT
//! Win64 work items. The driver owns the buffer and may reuse or free it
//! inside the callback. Keep all callback arguments in the queued record.
use super::{field, submit};
use alloc::collections::{BTreeSet, VecDeque};

/// WORK_QUEUE_TYPE: critical, hyper critical, real time and super critical. From
/// CustomPriorityWorkQueue on it is 32 and the priority of the thread, of which critical
/// work has 13. Work of a kind that we do not know still runs, or its driver waits for ever.
fn critical(queue: u32) -> bool {
    matches!(queue, 0 | 2 | 5 | 6 | 45..)
}

enum Callback {
    Executive,
    Io(u64),
    IoEx(u64),
}

pub(crate) struct Item {
    address: u64,
    routine: u64,
    argument: u64,
    callback: Callback,
    critical: bool,
}

impl Item {
    /// Work of our own for the same threads. It waits only once however often it comes.
    pub(super) fn own(routine: unsafe extern "win64" fn(u64)) -> Self {
        let routine = routine as *const () as u64;
        Self { address: routine, routine, argument: 0, callback: Callback::Executive, critical: false }
    }

    pub(crate) fn argument(&self) -> u64 {
        self.argument
    }

    /// The caller holds the driver's gate, but no queue lock.
    pub(crate) unsafe fn run(self) {
        match self.callback {
            Callback::Executive => {
                let f: unsafe extern "win64" fn(u64) = core::mem::transmute(self.routine);
                f(self.argument);
            }
            Callback::Io(device) => {
                let f: unsafe extern "win64" fn(u64, u64) = core::mem::transmute(self.routine);
                f(device, self.argument);
            }
            Callback::IoEx(device) => {
                let f: unsafe extern "win64" fn(u64, u64, u64) = core::mem::transmute(self.routine);
                f(device, self.argument, self.address);
            }
        }
    }
}

/// WORK_QUEUE_ITEM contains LIST_ENTRY, WorkerRoutine and Parameter.
/// Its list links belong to the driver outside the queue. Never use them
/// as pointers into kernel data structures.
pub(super) unsafe extern "win64" fn executive(p: *mut u8, queue: u32) {
    if p.is_null() {
        return;
    }
    let routine = field(p, 0x10);
    if routine != 0 {
        submit(Item {
            address: p as u64,
            routine,
            argument: field(p, 0x18),
            callback: Callback::Executive,
            critical: critical(queue),
        });
    }
}

unsafe fn device_item(p: *mut u8, routine: u64, argument: u64, callback: fn(u64) -> Callback) {
    if !p.is_null() && routine != 0 {
        submit(Item {
            address: p as u64,
            routine,
            argument,
            callback: callback(field(p, 0)),
            critical: false,
        });
    }
}

// Both Io calls specify DelayedWorkQueue.
pub(super) unsafe extern "win64" fn io(p: *mut u8, routine: u64, _queue: u32, argument: u64) {
    device_item(p, routine, argument, Callback::Io);
}

pub(crate) unsafe extern "win64" fn io_ex(p: *mut u8, routine: u64, _queue: u32, argument: u64) {
    device_item(p, routine, argument, Callback::IoEx);
}

/// Both classes share the domain's workers and scheduling priority.
/// Critical work is selected first, with FIFO order within each class.
#[derive(Default)]
pub(crate) struct Waiting {
    critical: VecDeque<(Item, u64)>,
    delayed: VecDeque<(Item, u64)>,
    pending: BTreeSet<u64>,
}

impl Waiting {
    pub(crate) const fn new() -> Self {
        Self { critical: VecDeque::new(), delayed: VecDeque::new(), pending: BTreeSet::new() }
    }

    pub(crate) fn push(&mut self, item: Item, since: u64) -> bool {
        if !self.pending.insert(item.address) {
            return false;
        }
        let queue = if item.critical { &mut self.critical } else { &mut self.delayed };
        queue.push_back((item, since));
        true
    }

    pub(crate) fn pop(&mut self) -> Option<(Item, u64)> {
        let next = self.critical.pop_front().or_else(|| self.delayed.pop_front())?;
        self.pending.remove(&next.0.address);
        Some(next)
    }

    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}
