//! Stops a program that touches certain memory, with the debug registers of
//! the processor.
//!
//! Each processor holds the registers of the process whose thread it runs. The
//! switch of threads must not wait for a lock, so the places are atomics.
//! They change only while the threads of the process stand still.
//!
//! The kernel also writes for a program, for example what `read` delivers. The
//! processor then remembers the access in DR6, and the program stops where the
//! system call returns.

use crate::arch::hal;
use crate::arch::x86::smp::{current_cpu_id, MAX_CPUS};
use crate::memory::address::PhysAddr;
use core::arch::asm;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Registers of the processor.
const PLACES: usize = 4;
/// Processes that use this at the same time.
const PROCESSES: usize = 16;
const USER_END: u64 = 1 << 47;
/// Bits of DR6 that say which register it was.
const HITS: u64 = 0xF;
/// The bits of DR6 and DR7 that are always one.
const DR6_NONE: u64 = 0xFFFF_0FF0;
const DR7_NONE: u64 = 0x400;

struct Slot {
    /// Page directory of the process, zero if the slot is free.
    space: AtomicU64,
    control: AtomicU64,
    places: [AtomicU64; PLACES],
    /// The last access of the kernel: thread in the upper half, registers
    /// below. Of two threads at the same moment, one stop is lost.
    hit: AtomicU64,
}

static SLOTS: [Slot; PROCESSES] = [const {
    Slot {
        space: AtomicU64::new(0),
        control: AtomicU64::new(0),
        places: [const { AtomicU64::new(0) }; PLACES],
        hit: AtomicU64::new(0),
    }
}; PROCESSES];
static USED: AtomicUsize = AtomicUsize::new(0);
/// Whose places the registers of a processor hold.
static LOADED: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

fn slot(space: u64) -> Option<&'static Slot> {
    if space == 0 || USED.load(Ordering::Acquire) == 0 {
        return None;
    }
    SLOTS.iter().find(|s| s.space.load(Ordering::Acquire) == space)
}

fn status() -> u64 {
    let value: u64;
    unsafe { asm!("mov {}, dr6", out(reg) value, options(nostack, nomem, preserves_flags)) };
    value
}

fn clear_status() {
    unsafe { asm!("mov dr6, {}", in(reg) DR6_NONE, options(nostack, nomem, preserves_flags)) };
}

fn set_control(value: u64) {
    unsafe { asm!("mov dr7, {}", in(reg) value, options(nostack, preserves_flags)) };
}

/// This processor goes on with `thread` of the process. Interrupts are off.
fn load(cpu: usize, space: u64) {
    let slot = slot(space);
    set_control(DR7_NONE);
    if let Some(slot) = slot {
        let place = |i: usize| slot.places[i].load(Ordering::Relaxed);
        unsafe {
            asm!("mov dr0, {}", in(reg) place(0), options(nostack, nomem, preserves_flags));
            asm!("mov dr1, {}", in(reg) place(1), options(nostack, nomem, preserves_flags));
            asm!("mov dr2, {}", in(reg) place(2), options(nostack, nomem, preserves_flags));
            asm!("mov dr3, {}", in(reg) place(3), options(nostack, nomem, preserves_flags));
        }
        set_control(slot.control.load(Ordering::Acquire) | DR7_NONE);
    }
    LOADED[cpu].store(if slot.is_some() { space } else { 0 }, Ordering::Relaxed);
}

/// The scheduler puts a thread of `space` in the place of `outgoing`.
#[inline]
pub(crate) fn switch(cpu: usize, outgoing: u32, space: u64) {
    let before = LOADED[cpu].load(Ordering::Relaxed);
    if before == 0 && USED.load(Ordering::Acquire) == 0 {
        return;
    }
    if before != 0 {
        keep(outgoing, before);
    }
    load(cpu, space);
}

/// Remember what the kernel did for `tid` so far.
fn keep(tid: u32, space: u64) {
    let bits = status() & HITS;
    if bits != 0 {
        clear_status();
        if let Some(slot) = slot(space) {
            slot.hit.store((tid as u64) << 32 | bits, Ordering::Release);
        }
    }
}

/// Before a thread returns to its program. The debugger may have changed the
/// places.
pub(super) fn refresh(space: PhysAddr) {
    on_this_cpu(|cpu| {
        if LOADED[cpu].load(Ordering::Relaxed) != 0 || USED.load(Ordering::Acquire) != 0 {
            load(cpu, space.as_u64());
        }
    });
}

/// Without a change of the processor in between.
fn on_this_cpu(f: impl FnOnce(usize)) {
    let on = hal::interrupts_enabled();
    hal::disable_interrupts();
    f(current_cpu_id() as usize);
    if on {
        hal::enable_interrupts();
    }
}

/// A guest gets the registers of this processor. Interrupts are off until
/// `resume`, which takes the result.
pub(crate) fn suspend() -> u64 {
    let space = LOADED[current_cpu_id() as usize].load(Ordering::Relaxed);
    if space != 0 {
        keep(crate::task::scheduler::current_tid(), space);
        set_control(DR7_NONE);
    }
    space
}

/// The guest has left `status` in DR6. Its accesses are not those of the
/// program that goes on here.
pub(crate) fn resume(space: u64, status: u64) {
    if space != 0 || status & HITS != 0 {
        clear_status();
    }
    if space != 0 {
        load(current_cpu_id() as usize, space);
    }
}

/// Which place the kernel has touched for this thread. Interrupts are off.
pub(super) fn touched(space: PhysAddr, tid: u32) -> Option<u64> {
    let slot = slot(space.as_u64())?;
    if LOADED[current_cpu_id() as usize].load(Ordering::Relaxed) == space.as_u64() {
        keep(tid, space.as_u64());
    }
    let hit = slot.hit.load(Ordering::Acquire);
    if hit >> 32 != tid as u64 {
        return None;
    }
    slot.hit.store(0, Ordering::Release);
    slot.place(hit)
}

/// Which place a debug exception of this process is about.
pub(super) fn named(space: PhysAddr, status: u64) -> Option<u64> {
    slot(space.as_u64())?.place(status)
}

impl Slot {
    /// The processor also names places that are not in use.
    fn place(&self, hits: u64) -> Option<u64> {
        let control = self.control.load(Ordering::Acquire);
        (0..PLACES)
            .find(|i| hits >> i & 1 != 0 && enabled(control, *i))
            .map(|i| self.places[i].load(Ordering::Relaxed))
    }
}

fn enabled(control: u64, i: usize) -> bool {
    control >> (i * 2) & 1 != 0
}

/// Bits of DR7 for one register, `None` if the processor cannot do it.
fn bits(i: usize, addr: u64, len: u64, reads: bool) -> Option<u64> {
    let size = match len {
        1 => 0,
        2 => 1,
        4 => 3,
        8 => 2,
        _ => return None,
    };
    if addr % len != 0 || addr > USER_END - len {
        return None;
    }
    let kind = size << 2 | if reads { 3 } else { 1 };
    Some(1 << (i * 2) | kind << (16 + i * 4))
}

fn mask(i: usize) -> u64 {
    3 << (i * 2) | 0xF << (16 + i * 4)
}

/// Caller holds the lock of the debugger, so there is one change at a time.
pub(super) fn add(space: PhysAddr, addr: u64, len: u64, reads: bool) -> bool {
    let space = space.as_u64();
    if space == 0 || bits(0, addr, len, reads).is_none() {
        return false;
    }
    let slot = match slot(space) {
        Some(slot) => slot,
        None => {
            let Some(free) = SLOTS.iter().find(|s| s.space.load(Ordering::Acquire) == 0) else { return false };
            free.control.store(0, Ordering::Relaxed);
            free.hit.store(0, Ordering::Relaxed);
            free.space.store(space, Ordering::Release);
            USED.fetch_add(1, Ordering::AcqRel);
            free
        }
    };
    let control = slot.control.load(Ordering::Acquire);
    // A slot that is in use has at least one place, so it never stays empty.
    let Some(i) = (0..PLACES).find(|i| !enabled(control, *i)) else { return false };
    slot.places[i].store(addr, Ordering::Relaxed);
    slot.control.store(control | bits(i, addr, len, reads).unwrap_or(0), Ordering::Release);
    true
}

pub(super) fn remove(space: PhysAddr, addr: u64, len: u64, reads: bool) -> bool {
    let Some(slot) = slot(space.as_u64()) else { return false };
    let control = slot.control.load(Ordering::Acquire);
    let found = (0..PLACES).find(|&i| {
        slot.places[i].load(Ordering::Relaxed) == addr && bits(i, addr, len, reads) == Some(control & mask(i))
    });
    let Some(i) = found else { return false };
    let rest = control & !mask(i);
    slot.control.store(rest, Ordering::Release);
    if rest == 0 {
        forget(space);
    }
    true
}

/// The process runs without a debugger, or is gone. Processors drop its places
/// at their next switch.
pub(super) fn forget(space: PhysAddr) {
    let Some(slot) = slot(space.as_u64()) else { return };
    slot.control.store(0, Ordering::Release);
    if slot.space.compare_exchange(space.as_u64(), 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        USED.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Reads and clears the reason of a debug exception.
pub(crate) fn take_status() -> u64 {
    let value = status();
    clear_status();
    value
}

/// Nobody wants to know about this access any more.
pub(super) fn drop_loaded() {
    on_this_cpu(|cpu| {
        set_control(DR7_NONE);
        LOADED[cpu].store(0, Ordering::Relaxed);
    });
}

/// Adds and removes places of a process that does not exist.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_places() -> [(&'static str, bool); 10] {
    // Not aligned to a page, so it is no page directory.
    let space = PhysAddr::new(0x1234);
    let used = USED.load(Ordering::Acquire);
    let refused = !add(space, 0x1001, 4, false) && !add(space, 0x1000, 3, false) && !add(space, USER_END, 1, false);
    let free = slot(0x1234).is_none();
    let all = (0..4).all(|i| add(space, 0x1000 + i * 8, 8, i == 3));
    let full = !add(space, 0x2000, 8, false);
    let control = slot(0x1234).map_or(0, |s| s.control.load(Ordering::Relaxed));
    let named = named(space, 0b0100) == Some(0x1010);
    let other = !remove(space, 0x1000, 4, false);
    let removed = remove(space, 0x1008, 8, false) && self::named(space, 0b0010).is_none();
    let again = add(space, 0x3002, 2, false) && self::named(space, 0b0010) == Some(0x3002);
    let counted = USED.load(Ordering::Acquire) == used + 1;
    forget(space);
    forget(space);
    let once = counted && USED.load(Ordering::Acquire) == used;
    [
        ("places the processor cannot watch are refused", refused),
        ("a refused place uses nothing", free),
        ("four places fit", all),
        ("a fifth does not", full),
        ("DR7 for four places of eight bytes", control == 0xB999_0055),
        ("a hit names its place", named),
        ("another size is another place", other),
        ("a removed place is not named", removed),
        ("its register can be used again", again && slot(0x1234).is_none()),
        ("giving up twice counts once", once),
    ]
}
