// SPDX-License-Identifier: MIT
//! Why did the desktop stand still? It asks for input every few milliseconds.
//! If it stays away, the timer interrupt records what its threads are doing at
//! that moment. The desktop prints the record itself as soon as it goes on.
use super::{get_cpu_id, Scheduler, ThreadState, KERNEL_PC_MIN, SCHEDULER};
use crate::{arch::x86::pit, sync::spinlock::Spinlock};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const PATIENCE_MS: u64 = 400;
const REPORTS: u32 = 8;

static THREAD: AtomicU32 = AtomicU32::new(0);
static POLLED: AtomicU64 = AtomicU64::new(0);
static BEAT: AtomicU64 = AtomicU64::new(0);
/// Longest time without this interrupt since the last poll
static SILENCE: AtomicU64 = AtomicU64::new(0);
/// Samples lost because somebody held the scheduler
static MISSED: AtomicU32 = AtomicU32::new(0);
static PRINTED: AtomicU32 = AtomicU32::new(0);
static RECORD: Spinlock<Option<Record>> = Spinlock::new(None);

/// Last timer interrupt of each processor, and the interrupt it handles now
static TIMER: [AtomicU64; super::MAX_CPUS] = [const { AtomicU64::new(0) }; super::MAX_CPUS];
static INSIDE: [AtomicU32; super::MAX_CPUS] = [const { AtomicU32::new(0) }; super::MAX_CPUS];
const NONE: u32 = 0;

/// Interrupts that can switch threads do not come back here, so they only
/// leave the time of the timer.
pub(crate) fn enter(cpu: usize, irq: u8) {
    if irq == 16 {
        TIMER[cpu].store(now(), Ordering::Relaxed);
        INSIDE[cpu].store(NONE, Ordering::Relaxed);
    } else if irq != 22 {
        INSIDE[cpu].store(u32::from(irq) + 1, Ordering::Relaxed);
    }
}
pub(crate) fn leave(cpu: usize) {
    INSIDE[cpu].store(NONE, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
struct Seen {
    state: ThreadState,
    cpu: usize,
    /// Who has that processor, and with which priority
    runs: [u8; 24],
    priority: u8,
    /// Milliseconds since its last timer interrupt, and what it handles
    timer: u64,
    inside: u32,
    queued: bool,
    calls: [u32; 8],
}
#[derive(Clone, Copy)]
struct Record {
    after: u64,
    desktop: Option<Seen>,
    painter: Option<Seen>,
}

fn now() -> u64 {
    pit::elapsed_100ns() / 10_000
}

/// Return addresses on the stack of a thread that is not running
fn calls(low: u64, sp: u64, top: u64) -> [u32; 8] {
    extern "C" {
        static __text_end: u8;
    }
    let end = core::ptr::addr_of!(__text_end) as u64;
    let mut out = [0; 8];
    let mut n = 0;
    if sp < low || sp & 7 != 0 {
        return out;
    }
    let mut at = sp;
    while n < out.len() && at + 8 <= top.min(sp + 2048) {
        let value = unsafe { (at as *const u64).read_volatile() };
        // Behind a near call
        if (KERNEL_PC_MIN + 8..end).contains(&value)
            && unsafe { ((value - 5) as *const u8).read_volatile() } == 0xe8
        {
            out[n] = value as u32;
            n += 1;
        }
        at += 8;
    }
    out
}

fn look(s: &Scheduler, index: usize) -> Seen {
    let t = &s.threads[index];
    let cpu = t.last_cpu;
    let mut seen = Seen {
        state: t.state.get(),
        cpu,
        runs: [0; 24],
        priority: 0,
        timer: now().saturating_sub(TIMER[cpu].load(Ordering::Relaxed)),
        inside: INSIDE[cpu].load(Ordering::Relaxed),
        queued: s.per_cpu[cpu].run_queue.contains(t.tid),
        calls: [0; 8],
    };
    if let Some(other) = s.current_idx(cpu) {
        let other = &s.threads[other];
        let name = other.name_str().as_bytes();
        let n = name.len().min(24);
        seen.runs[..n].copy_from_slice(&name[..n]);
        seen.priority = other.priority;
    }
    if seen.state != ThreadState::Running && t.context.save_complete == 1 {
        seen.calls = calls(t.kernel_stack_bottom(), t.context.get_sp(), t.kernel_stack_top());
    }
    seen
}

/// From the timer interrupt of the first processor
pub(crate) fn tick() {
    let now = now();
    SILENCE.fetch_max(now.saturating_sub(BEAT.swap(now, Ordering::Relaxed)), Ordering::Relaxed);
    let tid = THREAD.load(Ordering::Relaxed);
    let after = now.saturating_sub(POLLED.load(Ordering::Relaxed));
    if tid == 0 || after < PATIENCE_MS || PRINTED.load(Ordering::Relaxed) >= REPORTS {
        return;
    }
    let Some(mut record) = RECORD.try_lock() else { return };
    if record.is_some() {
        return;
    }
    let Some(guard) = SCHEDULER.try_lock() else {
        MISSED.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let Some(s) = guard.as_ref() else { return };
    let find = |f: &dyn Fn(&super::Thread) -> bool| {
        s.threads.iter().position(|t| f(t)).map(|i| look(s, i))
    };
    *record = Some(Record {
        after,
        desktop: find(&|t| t.tid == tid),
        painter: find(&|t| t.name_str() == "compositor/gpu"),
    });
}

/// Say when work had to leave a processor that did not wake up.
fn moved() {
    static SAID: AtomicU32 = AtomicU32::new(0);
    if super::rescue::MOVED.load(Ordering::Relaxed) == 0 || SAID.load(Ordering::Relaxed) >= REPORTS {
        return;
    }
    let count = super::rescue::MOVED.swap(0, Ordering::Relaxed);
    let from = super::rescue::LEFT.swap(0, Ordering::Relaxed);
    SAID.fetch_add(1, Ordering::Relaxed);
    crate::serial_println!(
        "[sched] {} threads left CPUs {:#x} that did not take them, longest wait {} ms, last thread {}",
        count, from, super::rescue::LONGEST.swap(0, Ordering::Relaxed), super::rescue::WHO.load(Ordering::Relaxed)
    );
    for cpu in (0..32).filter(|c| from & 1 << c != 0) {
        crate::serial_println!(
            "[sched] CPU {}: looked {} times, found the scheduler busy {} times, last timer {} ms ago, interrupt {}",
            cpu, super::rescue::LAST[cpu][0].load(Ordering::Relaxed), super::rescue::LAST[cpu][1].load(Ordering::Relaxed),
            now().saturating_sub(TIMER[cpu].load(Ordering::Relaxed)),
            INSIDE[cpu].load(Ordering::Relaxed) as i32 - 1
        );
    }
}

/// The desktop asks for input.
pub(crate) fn polled() {
    moved();
    let now = now();
    let before = POLLED.swap(now, Ordering::Relaxed);
    let known = THREAD.swap(super::current_tid(), Ordering::Relaxed) != 0;
    let silence = SILENCE.swap(0, Ordering::Relaxed);
    let missed = MISSED.swap(0, Ordering::Relaxed);
    let gap = now.saturating_sub(before);
    if gap < PATIENCE_MS {
        return;
    }
    let record = RECORD.lock().take();
    if !known || PRINTED.fetch_add(1, Ordering::Relaxed) >= REPORTS {
        return;
    }
    crate::serial_println!(
        "[desktop] stood still for {} ms, timer silent for up to {} ms, scheduler busy {} times, now on CPU {}",
        gap, silence, missed, get_cpu_id()
    );
    let Some(record) = record else { return };
    for (name, seen) in [("desktop", record.desktop), ("painter", record.painter)] {
        let Some(seen) = seen else { continue };
        let end = seen.runs.iter().position(|b| *b == 0).unwrap_or(24);
        crate::serial_println!(
            "[desktop] after {} ms {}: {:?}, queued {}, CPU {} runs {} at {}, timer {} ms ago, interrupt {}, {:x?}",
            record.after, name, seen.state, seen.queued, seen.cpu,
            core::str::from_utf8(&seen.runs[..end]).unwrap_or("?"),
            seen.priority, seen.timer, seen.inside as i32 - 1, seen.calls
        );
    }
}
