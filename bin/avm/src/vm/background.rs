//! Slow work on disk images, outside the thread that runs the processors.
//! A job takes the storage along and brings it back. So nobody else can use
//! the file in the meantime, and the guest sees a busy drive.
use super::storage::{read_storage, write_storage, Storage};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Read(usize),
    Write(usize),
    Flush,
}

impl Work {
    pub(super) fn writes(self) -> bool {
        matches!(self, Self::Write(_))
    }
}

pub(super) struct Task {
    pub work: Work,
    pub data: Vec<u8>,
    /// Written data has to be safe before the guest hears of it.
    pub flush: bool,
    pub ok: bool,
}

pub(super) struct Job {
    pub storage: Storage,
    /// Carried out one after the other.
    pub tasks: Vec<Task>,
}

impl Job {
    pub(super) fn one(storage: Storage, work: Work, data: Vec<u8>, flush: bool) -> Self {
        let mut tasks = Vec::with_capacity(1);
        tasks.push(Task { work, data, flush, ok: false });
        Self { storage, tasks }
    }

    fn run(&mut self) {
        let storage = &mut self.storage;
        for task in &mut self.tasks {
            let done = match task.work {
                Work::Read(at) => read_storage(storage, at, at + task.data.len(), &mut task.data),
                Work::Write(at) => write_storage(storage, at, &task.data),
                Work::Flush => true,
            };
            task.ok = done && (!(task.flush || task.work == Work::Flush) || storage.flush());
        }
    }
}

const SLOT_COUNT: usize = 4;

/// One drive or channel. It has at most one job at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Background {
    slot: usize,
    busy: bool,
}

impl Background {
    pub(super) const PRIMARY: Self = Self { slot: 0, busy: false };
    pub(super) const DVD: Self = Self { slot: 1, busy: false };
    pub(super) const SECONDARY: Self = Self { slot: 2, busy: false };

    /// For the disks of `virtio/disk.rs`, which replace the IDE ones.
    pub(super) const fn disk(index: usize) -> Self {
        Self { slot: [0, 2, 3][index], busy: false }
    }

    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    pub(super) fn submit(&mut self, job: Job) {
        debug_assert!(!self.busy);
        self.busy = true;
        worker::submit(self.slot, job);
    }

    /// The finished job.
    pub(super) fn take(&mut self) -> Option<Job> {
        let job = self.busy.then(|| worker::take(self.slot)).flatten()?;
        self.busy = false;
        Some(job)
    }

    /// Wait for the job, for example before the file is closed.
    pub(super) fn settle(&mut self) -> Option<Job> {
        while self.busy {
            if let Some(job) = self.take() {
                return Some(job);
            }
            anyos_std::process::sleep(1);
        }
        None
    }
}

/// End the threads that have nothing to do. A thread owns a copy of every
/// file that was open when it started, so a closed disk stays locked and a
/// file opened later is unknown to it. The next job starts a new one.
pub(super) fn rest() {
    worker::rest();
}

/// Start the threads now. They end together with the thread that starts them.
#[cfg(not(target_os = "linux"))]
pub(super) fn prepare() {
    worker::prepare();
}

/// The guest gave a medium back. Only the first thread of the machine can
/// close the file, see `tidy`.
pub(super) fn discard(fd: u32) {
    worker::discard(fd);
}

/// Close a medium that the guest gave back. `prepare` starts the threads again.
#[cfg(not(target_os = "linux"))]
pub(super) fn tidy(prepare: bool) {
    worker::tidy(prepare);
}

#[cfg(not(target_os = "linux"))]
mod worker {
    use super::{Job, SLOT_COUNT};
    use anyos_std::{ipc, process};
    use core::{
        cell::UnsafeCell,
        sync::atomic::{AtomicU32, Ordering},
    };

    const IDLE: u32 = 0;
    const READY: u32 = 1;
    const DONE: u32 = 2;
    const STOP: u32 = 3;

    struct Slot {
        state: AtomicU32,
        /// Wakes the thread. 0 as long as there is none.
        channel: AtomicU32,
        job: UnsafeCell<Option<Job>>,
        /// Only the thread of the processors uses the handle.
        thread: UnsafeCell<Option<process::Thread>>,
    }
    // READY hands the job to the thread of the slot, DONE hands it back.
    unsafe impl Sync for Slot {}

    static SLOTS: [Slot; SLOT_COUNT] = [const {
        Slot {
            state: AtomicU32::new(IDLE),
            channel: AtomicU32::new(0),
            job: UnsafeCell::new(None),
            thread: UnsafeCell::new(None),
        }
    }; SLOT_COUNT];
    const THREADS: [fn(); SLOT_COUNT] =
        [|| serve(&SLOTS[0]), || serve(&SLOTS[1]), || serve(&SLOTS[2]), || serve(&SLOTS[3])];

    fn start(index: usize) -> bool {
        let slot = &SLOTS[index];
        if slot.channel.load(Ordering::Acquire) != 0 {
            return true;
        }
        let channel = ipc::evt_chan_create(&alloc::format!("avm-disk-{}-{index}", process::getpid()));
        if channel == 0 || channel == u32::MAX {
            return false;
        }
        slot.channel.store(channel, Ordering::Release);
        match process::Thread::spawn(THREADS[index], "avm-disk") {
            Ok(thread) => {
                unsafe { *slot.thread.get() = Some(thread) };
                true
            }
            Err(_) => {
                slot.channel.store(0, Ordering::Release);
                ipc::evt_chan_destroy(channel);
                false
            }
        }
    }

    pub(super) fn submit(index: usize, mut job: Job) {
        let slot = &SLOTS[index];
        let started = start(index);
        if !started {
            job.run();
        }
        unsafe { *slot.job.get() = Some(job) };
        slot.state.store(if started { READY } else { DONE }, Ordering::Release);
        if started {
            ipc::evt_chan_emit(slot.channel.load(Ordering::Acquire), &[1, 0, 0, 0, 0]);
        }
    }

    pub(super) fn take(index: usize) -> Option<Job> {
        let slot = &SLOTS[index];
        if slot.state.load(Ordering::Acquire) != DONE {
            return None;
        }
        let job = unsafe { (*slot.job.get()).take() };
        slot.state.store(IDLE, Ordering::Release);
        job
    }

    /// File of a medium that the guest gave back. There is one drive.
    static DISCARDED: AtomicU32 = AtomicU32::new(u32::MAX);

    pub(super) fn prepare() {
        for index in 0..SLOTS.len() {
            start(index);
        }
    }

    pub(super) fn discard(fd: u32) {
        DISCARDED.store(fd, Ordering::Release);
    }

    pub(super) fn tidy(prepare: bool) {
        let fd = DISCARDED.swap(u32::MAX, Ordering::AcqRel);
        if fd != u32::MAX {
            anyos_std::fs::close(fd);
            rest();
            if prepare {
                self::prepare();
            }
        }
    }

    pub(super) fn rest() {
        for slot in &SLOTS {
            let channel = slot.channel.load(Ordering::Acquire);
            if channel == 0 || slot.state.load(Ordering::Acquire) != IDLE {
                continue;
            }
            slot.state.store(STOP, Ordering::Release);
            ipc::evt_chan_emit(channel, &[1, 0, 0, 0, 0]);
            if let Some(thread) = unsafe { (*slot.thread.get()).take() } {
                thread.join();
            }
            ipc::evt_chan_destroy(channel);
            slot.channel.store(0, Ordering::Release);
            slot.state.store(IDLE, Ordering::Release);
        }
    }

    fn serve(slot: &Slot) {
        let channel = slot.channel.load(Ordering::Acquire);
        let events = ipc::evt_chan_subscribe(channel, 0);
        while slot.state.load(Ordering::Acquire) != STOP {
            if slot.state.load(Ordering::Acquire) == READY {
                if let Some(job) = unsafe { (*slot.job.get()).as_mut() } {
                    job.run();
                }
                slot.state.store(DONE, Ordering::Release);
                super::super::crew::ring(|| slot.state.load(Ordering::Acquire) == DONE);
            }
            // An event sent before the subscription is missed, hence the limit.
            ipc::evt_chan_wait(channel, events, 100);
            while ipc::evt_chan_poll(channel, events, &mut [0; 5]) {}
        }
        ipc::evt_chan_unsubscribe(channel, events);
    }
}

/// Host tests carry out the job when they ask for it.
#[cfg(target_os = "linux")]
mod worker {
    use super::{Job, SLOT_COUNT};
    use std::cell::RefCell;
    std::thread_local!(static JOBS: RefCell<[Option<Job>; SLOT_COUNT]> = const { RefCell::new([const { None }; SLOT_COUNT]) });

    pub(super) fn rest() {}

    pub(super) fn discard(fd: u32) {
        anyos_std::fs::close(fd);
    }

    pub(super) fn submit(index: usize, job: Job) {
        JOBS.with(|jobs| jobs.borrow_mut()[index] = Some(job));
    }

    pub(super) fn take(index: usize) -> Option<Job> {
        let mut job = JOBS.with(|jobs| jobs.borrow_mut()[index].take())?;
        job.run();
        Some(job)
    }
}
