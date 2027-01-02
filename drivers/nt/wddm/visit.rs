// SPDX-License-Identifier: MIT
//! Private data of a program can hold addresses of its memory. Windows calls
//! `DxgkDdiEscape` in the program, here the control thread of the card does it. So that
//! thread takes the address space of the one program that waits for it, for this one
//! call. Every other thread of a driver stays without memory of programs.
//!
//! The entry of the thread names the address space that it visits. The scheduler keeps
//! it until the thread has left it, also if the program ends in the middle or the
//! driver never comes back, and sends it what other processors have to forget.
//!
//! A page that is not there yet is brought by the waiting thread of the program itself,
//! with the rights of the program. One that is there but closed to the program itself
//! (`PAGE_NOACCESS`) can be read all the same. It is its own memory.
use super::super::{context, seh::{self, Trap, ACCESS_VIOLATION}};
use crate::{arch::x86::pit, memory::{address::PhysAddr, virtual_mem}, sync::spinlock::Spinlock, task::scheduler};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const PAGE: u64 = 4096;
/// `MmUserProbeAddress`
const USER_END: u64 = 0x7fff_ffff_0000;
const MISALIGNED: u32 = 0x8000_0002;

// In the low bits of `wanted`, beside the address of a page
const ASKED: u64 = 1;
const TO_WRITE: u64 = 2;
const THERE: u64 = 4;
const MISSING: u64 = 8;
/// So long may a whole call wait for pages. A program whose thread is suspended brings
/// none, and the card has to go on for the others. Less than what the watch of
/// `desktop.rs` and `cards.rs` allows a driver.
const PATIENCE_MS: u32 = 2_000;
/// So often in a row may the same page be gone again.
const TRIES: u32 = 8;

/// The thread of a program that waits for the driver
pub(super) struct Caller {
    thread: u32,
    space: PhysAddr,
    /// The first address after those that it can have
    end: u64,
    wanted: AtomicU64,
    /// What is left of `PATIENCE_MS`
    patience: AtomicU32,
    last: AtomicU64,
    again: AtomicU32,
}

/// Who visits whom: number of the driver's thread, page table it had before
struct Visit {
    guest: u32,
    former: u64,
    caller: Arc<Caller>,
}
static VISITS: Spinlock<Vec<Visit>> = Spinlock::new(Vec::new());

fn host() -> Option<Arc<Caller>> {
    let own = scheduler::current_tid();
    VISITS.lock().iter().find(|v| v.guest == own).map(|v| v.caller.clone())
}

impl Caller {
    /// The current thread, which belongs to the program with the address space `owner`
    pub(super) fn current(owner: u64, end: u64) -> Arc<Self> {
        Arc::new(Self {
            thread: scheduler::current_tid(),
            space: PhysAddr::new(owner),
            end: end.min(USER_END),
            wanted: AtomicU64::new(0),
            patience: AtomicU32::new(PATIENCE_MS),
            last: AtomicU64::new(0),
            again: AtomicU32::new(0),
        })
    }
    /// Runs `work` with the memory of the program. None if the program is gone. If the
    /// driver crashes in it, `over` does the rest.
    pub(super) fn with<T>(self: &Arc<Self>, work: impl FnOnce() -> T) -> Option<T> {
        let guest = scheduler::current_tid();
        let mut visits = VISITS.lock();
        if visits.iter().any(|v| v.guest == guest) {
            return None;
        }
        // The entry comes first: whoever ends this thread finds it.
        visits.push(Visit { guest, former: 0, caller: self.clone() });
        drop(visits);
        let former = scheduler::visit_address_space(self.thread, self.space);
        match former {
            Some(former) => VISITS.lock().iter_mut().filter(|v| v.guest == guest).for_each(|v| v.former = former),
            None => {
                over();
                return None;
            }
        }
        context::visiting(true);
        let result = work();
        over();
        Some(result)
    }
    /// For the thread of the program while it waits: brings a page that the driver misses.
    pub(super) fn bring(&self, bring: &dyn Fn(u64, bool) -> bool) {
        let asked = self.wanted.load(Ordering::Acquire);
        if asked & ASKED == 0 {
            return;
        }
        let page = asked & !(PAGE - 1);
        let answer = page | if bring(page, asked & TO_WRITE != 0) { THERE } else { MISSING };
        // The driver may have given up meanwhile.
        let _ = self.wanted.compare_exchange(asked, answer, Ordering::AcqRel, Ordering::Relaxed);
    }
    /// For the thread of the driver. Others have the driver while it waits.
    fn ask(&self, page: u64, write: bool) -> bool {
        let again = if self.last.swap(page, Ordering::Relaxed) == page { self.again.fetch_add(1, Ordering::Relaxed) + 1 } else { 0 };
        if again == 0 {
            self.again.store(0, Ordering::Relaxed);
        } else if again >= TRIES {
            return false;
        }
        let asked = page | ASKED | if write { TO_WRITE } else { 0 };
        self.wanted.store(asked, Ordering::Release);
        let waits = || scheduler::has_address_space(self.thread, self.space);
        let (left, start) = (self.patience.load(Ordering::Relaxed), pit::get_ticks());
        context::wait(Some(left.into()), || self.wanted.load(Ordering::Acquire) != asked || !waits());
        let took = pit::get_ticks().wrapping_sub(start);
        self.patience.store(left.saturating_sub(took), Ordering::Relaxed);
        self.wanted.swap(0, Ordering::AcqRel) == page | THERE
    }
}

/// This thread goes back to the address space without a program. Also when it ends.
pub(in crate::drivers::nt) fn over() {
    context::visiting(false);
    let own = scheduler::current_tid();
    let visit = {
        let mut visits = VISITS.lock();
        visits.iter().position(|v| v.guest == own).map(|i| visits.swap_remove(i))
    };
    if let Some(former) = visit.map(|v| v.former).filter(|f| *f != 0) {
        scheduler::leave_address_space(former);
    }
}

/// A page fault in code of a driver or in a function of the kernel for it. True if
/// the instruction can run again. `interrupts`: they were on.
pub(in crate::drivers::nt) fn resolve(address: u64, error: u64, interrupts: bool) -> bool {
    const PRESENT: u64 = 1;
    const WRITE: u64 = 2;
    const OTHER: u64 = !(PRESENT | WRITE);
    if address == 0 || address >= USER_END || error & OTHER != 0 {
        return false;
    }
    let Some(caller) = host().filter(|c| address < c.end) else { return false };
    if error & PRESENT != 0 {
        // A page that the program shares with another one until somebody writes
        return error & WRITE != 0 && virtual_mem::handle_cow_fault(address, interrupts);
    }
    if !interrupts || context::irql() >= 2 {
        return false;
    }
    crate::arch::hal::enable_interrupts();
    let there = caller.ask(address & !(PAGE - 1), error & WRITE != 0);
    crate::arch::hal::disable_interrupts();
    there
}

/// Raises an exception unless a program can have these addresses.
fn check(at: u64, bytes: u64, align: u32, trap: *mut Trap) -> Option<Arc<Caller>> {
    let caller = host();
    if bytes == 0 {
        return caller;
    }
    if align > 1 && at & (u64::from(align) - 1) != 0 {
        drop(caller);
        seh::throw(trap, MISALIGNED);
    }
    let end = caller.as_ref().map_or(USER_END, |c| c.end);
    if at.checked_add(bytes).is_none_or(|last| last > end) {
        drop(caller);
        seh::throw(trap, ACCESS_VIOLATION);
    }
    caller
}
seh::entry!(probe_read => read_for);
seh::entry!(probe_write => write_for);
/// `ProbeForRead` only looks at the addresses. Reading tells whether something is there.
extern "win64" fn read_for(at: u64, bytes: u64, align: u32, trap: *mut Trap) {
    check(at, bytes, align, trap);
}
/// `ProbeForWrite` also brings every page, ready to be written.
extern "win64" fn write_for(at: u64, bytes: u64, align: u32, trap: *mut Trap) {
    let caller = check(at, bytes, align, trap);
    if bytes == 0 {
        return;
    }
    let mut page = at & !(PAGE - 1);
    while page < at + bytes {
        let there = virtual_mem::user_page_writable(page)
            || caller.as_ref().is_some_and(|c| context::irql() < 2 && c.ask(page, true));
        if !there {
            drop(caller);
            seh::throw(trap, ACCESS_VIOLATION);
        }
        page += PAGE;
    }
}
