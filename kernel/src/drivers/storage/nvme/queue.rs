//! A pair of queues: commands to the drive, answers back. Each has its own
//! lock and interrupt, so processors do not wait for each other.

use super::{Command, Completion};
use crate::memory::{physical, physmap::ptr};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, Ordering};

/// Commands under way at the same time
pub(super) const SLOTS: usize = 32;
const PAGE: u64 = 4096;

/// No answer yet
const PENDING: u32 = u32::MAX;
/// The drive had to be started again. The command never ended.
pub(super) const LOST: u32 = u32::MAX - 1;

struct State {
    tail: u16,
    head: u16,
    phase: bool,
    free: u32,
    /// The drive takes commands.
    open: bool,
}

struct Slot {
    result: AtomicU32,
    waiter: AtomicU32,
}

pub(super) struct Queue {
    pub(super) id: u16,
    pub(super) entries: u16,
    pub(super) commands: u64,
    pub(super) answers: u64,
    /// One page per slot for the list of memory pages
    lists: u64,
    tail_bell: u64,
    head_bell: u64,
    state: Spinlock<State>,
    slots: [Slot; SLOTS],
    /// The interrupt of this queue arrives.
    pub(super) interrupts: AtomicBool,
    missed: AtomicU32,
}

impl Queue {
    pub(super) fn new(id: u16, entries: u16, bells: u64, stride: u64) -> Option<Self> {
        let slots = SLOTS.min(entries as usize - 1);
        let commands = physical::alloc_frame()?;
        let answers = physical::alloc_frame()?;
        let lists = physical::alloc_contiguous(SLOTS)?;
        Some(Self {
            id,
            entries,
            commands: commands.as_u64(),
            answers: answers.as_u64(),
            lists: lists.as_u64(),
            tail_bell: bells + 2 * u64::from(id) * stride,
            head_bell: bells + (2 * u64::from(id) + 1) * stride,
            state: Spinlock::new(State {
                tail: 0,
                head: 0,
                phase: true,
                free: ((1u64 << slots) - 1) as u32,
                open: false,
            }),
            slots: [const { Slot { result: AtomicU32::new(0), waiter: AtomicU32::new(0) } }; SLOTS],
            interrupts: AtomicBool::new(false),
            missed: AtomicU32::new(0),
        })
    }

    /// Empty queues for a drive that starts. It does not use them yet.
    pub(super) fn reset(&self) {
        let mut state = self.state.lock();
        for page in [self.commands, self.answers] {
            unsafe { core::ptr::write_bytes(ptr::<u8>(page), 0, PAGE as usize) };
        }
        (state.tail, state.head, state.phase) = (0, 0, true);
    }
    pub(super) fn open(&self) {
        self.state.lock().open = true;
    }
    /// Nothing new starts.
    pub(super) fn close(&self) {
        self.state.lock().open = false;
    }
    /// The drive stands and no longer uses the memory of its commands.
    pub(super) fn lose_all(&self) {
        for slot in &self.slots {
            if slot.result.compare_exchange(PENDING, LOST, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                wake(slot.waiter.swap(0, Ordering::AcqRel));
            }
        }
    }

    pub(super) fn claim(&self) -> Option<usize> {
        let mut state = self.state.lock();
        let slot = state.free.trailing_zeros() as usize;
        if slot >= SLOTS {
            return None;
        }
        state.free &= !(1 << slot);
        Some(slot)
    }
    pub(super) fn release(&self, slot: usize) {
        self.state.lock().free |= 1 << slot;
    }
    /// Physical address of the page list of a slot
    pub(super) fn list(&self, slot: usize) -> u64 {
        self.lists + slot as u64 * PAGE
    }

    /// Hand over commands, all with one message to the drive.
    pub(super) fn push(&self, commands: &[(usize, Command)]) {
        let mut state = self.state.lock();
        if !state.open {
            for (slot, _) in commands {
                self.slots[*slot].result.store(LOST, Ordering::Release);
            }
            return;
        }
        for (slot, command) in commands {
            self.slots[*slot].waiter.store(0, Ordering::Relaxed);
            self.slots[*slot].result.store(PENDING, Ordering::Release);
            let mut command = *command;
            command.id = *slot as u16;
            unsafe {
                ptr::<Command>(self.commands + u64::from(state.tail) * 64).write_volatile(command);
            }
            state.tail = (state.tail + 1) % self.entries;
        }
        fence(Ordering::SeqCst);
        #[cfg(target_arch = "aarch64")]
        super::arm::before_mmio();
        unsafe { (self.tail_bell as *mut u32).write_volatile(u32::from(state.tail)) };
    }

    /// Take the answers of the drive. Returns how many there were.
    pub(super) fn reap(&self, irq: bool) -> usize {
        let mut waiters = [0u32; SLOTS];
        let mut found = 0;
        {
            let Some(mut state) = (if irq { Some(self.state.lock()) } else { self.state.try_lock() }) else {
                return 0;
            };
            if !state.open {
                return 0;
            }
            while found < SLOTS {
                let at = ptr::<Completion>(self.answers + u64::from(state.head) * 16);
                let Some(answer) = (unsafe { super::read_completion(at, state.phase) }) else { break };
                state.head = (state.head + 1) % self.entries;
                if state.head == 0 {
                    state.phase = !state.phase;
                }
                if let Some(slot) = self.slots.get(usize::from(answer.id)) {
                    slot.result.store(u32::from(answer.status >> 1), Ordering::Release);
                    waiters[found] = slot.waiter.swap(0, Ordering::AcqRel);
                }
                found += 1;
            }
            if found > 0 {
                #[cfg(target_arch = "aarch64")]
                super::arm::before_mmio();
                unsafe { (self.head_bell as *mut u32).write_volatile(u32::from(state.head)) };
            }
        }
        for i in 0..found {
            if waiters[i] != 0 && !waiters[..i].contains(&waiters[i]) {
                wake(waiters[i]);
            }
        }
        found
    }

    /// Slots of `mask` whose command has ended
    pub(super) fn ended(&self, mask: u32) -> u32 {
        (0..SLOTS)
            .filter(|s| mask & 1 << s != 0 && self.slots[*s].result.load(Ordering::Acquire) != PENDING)
            .fold(0, |all, s| all | 1 << s)
    }
    /// Zero, the error of the drive, or `LOST`
    pub(super) fn result(&self, slot: usize) -> u32 {
        self.slots[slot].result.load(Ordering::Acquire)
    }

    pub(super) fn interrupted(&self) {
        if self.reap(true) > 0 {
            self.missed.store(0, Ordering::Relaxed);
        }
    }

    /// Sleep until the interrupt, but no longer than a few milliseconds.
    pub(super) fn sleep(&self, mask: u32) {
        let tid = scheduler::current_tid();
        let waiting = |tid| {
            for slot in (0..SLOTS).filter(|s| mask & 1 << s != 0) {
                self.slots[slot].waiter.store(tid, Ordering::Release);
            }
        };
        let until = crate::arch::hal::timer_current_ticks()
            .wrapping_add((crate::arch::hal::timer_frequency_hz() as u32 / 100).max(2));
        // Sleep first and look again then. An answer in between finds a
        // thread that it can wake.
        let flags = crate::arch::hal::save_and_disable_interrupts();
        waiting(tid);
        scheduler::prepare_to_block_until(until);
        if self.ended(mask) != 0 {
            scheduler::wake_thread(tid);
        }
        crate::arch::hal::restore_interrupt_state(flags);
        scheduler::schedule();
        waiting(0);
        // Some computers lose the messages of a device. Look for answers
        // without them then.
        let late = crate::arch::hal::timer_current_ticks().wrapping_sub(until) as i32 >= 0;
        if late && self.reap(false) > 0 && self.missed.fetch_add(1, Ordering::Relaxed) == 8 {
            crate::serial_println!("NVMe: no interrupts for queue {}, asking the drive instead", self.id);
            self.interrupts.store(false, Ordering::Relaxed);
        }
    }
}

fn wake(tid: u32) {
    if tid != 0 && !scheduler::try_wake_thread(tid) {
        scheduler::deferred_wake(tid);
    }
}
