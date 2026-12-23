//! Recording what a process spends its time on.
//!
//! Every tick of processor time is charged where the thread returns to user
//! mode: to the interrupted instruction, or to the system call that used it.
//! Nothing is patched and no thread stops. The buffers have a fixed size, what
//! does not fit is counted as lost.

use super::{session, Regs, INT3, STATE, USER_END};
use crate::arch::x86::pit;
use crate::memory::address::PhysAddr;
use crate::memory::virtual_mem::debug_access::{access, Access};
use crate::task::scheduler;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

const BUFFER: usize = 1024 * 1024;
const MAX_CALLS: usize = 512;
const MAX_DEPTH: usize = 48;
/// The program itself used the time.
const PROGRAM: u32 = u32::MAX;
/// The system used it outside of a call, for example to bring in memory.
const SYSTEM: u32 = u32::MAX - 1;

/// Followed by `depth` addresses, the innermost first. Shared with
/// `anyos_std::debug::Sample`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Sample {
    /// Since the start, in microseconds.
    time: u64,
    tid: u32,
    /// Milliseconds of processor time.
    ticks: u32,
    call: u32,
    depth: u32,
}

/// Shared with `anyos_std::debug::CallTotal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Total {
    call: u32,
    count: u32,
    /// Microseconds, with the time spent waiting.
    time: u64,
    longest: u64,
}

struct Meter {
    tid: u32,
    system: u64,
    program: u64,
    /// The call in progress and its start.
    call: Option<(u32, u64)>,
}

pub(super) struct Recording {
    start: u64,
    samples: Vec<u8>,
    calls: Vec<Total>,
    meters: Vec<Meter>,
    lost: u32,
    files: String,
}

static RECORDINGS: AtomicUsize = AtomicUsize::new(0);

impl Drop for Recording {
    fn drop(&mut self) {
        RECORDINGS.fetch_sub(1, Ordering::Release);
    }
}

#[inline]
fn active() -> bool {
    RECORDINGS.load(Ordering::Acquire) != 0
}

fn now() -> u64 {
    pit::elapsed_100ns() / 10
}

impl Recording {
    fn new() -> Option<Self> {
        let mut samples = Vec::new();
        samples.try_reserve_exact(BUFFER).ok()?;
        RECORDINGS.fetch_add(1, Ordering::Release);
        Some(Self {
            start: now(),
            samples,
            calls: Vec::with_capacity(MAX_CALLS),
            meters: Vec::new(),
            lost: 0,
            files: String::new(),
        })
    }

    fn meter(&mut self, tid: u32, times: (u64, u64)) -> &mut Meter {
        let i = self.meters.iter().position(|m| m.tid == tid).unwrap_or_else(|| {
            self.meters.push(Meter { tid, system: times.0, program: times.1, call: None });
            self.meters.len() - 1
        });
        &mut self.meters[i]
    }

    fn add(&mut self, tid: u32, ticks: u64, call: u32, stack: &[u64]) {
        let size = core::mem::size_of::<Sample>() + stack.len() * 8;
        if self.samples.len() + size > BUFFER {
            self.lost = self.lost.saturating_add(ticks as u32);
            return;
        }
        let sample = Sample { time: now() - self.start, tid, ticks: ticks as u32, call, depth: stack.len() as u32 };
        // SAFETY: `Sample` has no padding.
        self.samples.extend_from_slice(unsafe {
            core::slice::from_raw_parts((&sample as *const Sample).cast(), core::mem::size_of::<Sample>())
        });
        for address in stack {
            self.samples.extend_from_slice(&address.to_le_bytes());
        }
    }

    fn count(&mut self, call: u32, time: u64) {
        let i = match self.calls.binary_search_by_key(&call, |c| c.call) {
            Ok(i) => i,
            Err(_) if self.calls.len() == MAX_CALLS => return,
            Err(i) => {
                self.calls.insert(i, Total { call, count: 0, time: 0, longest: 0 });
                i
            }
        };
        let total = &mut self.calls[i];
        total.count = total.count.saturating_add(1);
        total.time += time;
        total.longest = total.longest.max(time);
    }
}

// ---- Hooks of the recorded process ----

/// The current thread returns to user mode, or enters the system with `call`.
/// `leaving` is true at the end of a call.
fn charge(regs: &Regs, enters: Option<u32>, leaving: bool) {
    let Some(process) = scheduler::current_process() else { return };
    {
        let mut state = STATE.lock();
        if !state.of_space(process.space).is_some_and(|s| s.record.is_some()) {
            return;
        }
    }
    let Some(times) = scheduler::current_cpu_times() else { return };
    let tid = scheduler::current_tid();
    let mut stack = [0; MAX_DEPTH];
    let depth = {
        let mut state = STATE.lock();
        let Some(record) = state.of_space(process.space).and_then(|s| s.record.as_mut()) else { return };
        let meter = record.meter(tid, times);
        if times == (meter.system, meter.program) {
            0
        } else {
            drop(state);
            walk(process.space, regs, &mut stack)
        }
    };
    let mut state = STATE.lock();
    let Some(record) = state.of_space(process.space).and_then(|s| s.record.as_mut()) else { return };
    let meter = record.meter(tid, times);
    let system = times.0.wrapping_sub(meter.system);
    let program = times.1.wrapping_sub(meter.program);
    (meter.system, meter.program) = times;
    let call = if leaving { meter.call.take() } else { None };
    if let Some(number) = enters {
        meter.call = Some((number, now()));
    }
    // The clock of a thread never runs backwards by more than a wrap.
    if (1..1 << 31).contains(&program) {
        record.add(tid, program, PROGRAM, &stack[..depth]);
    }
    if (1..1 << 31).contains(&system) {
        record.add(tid, system, call.map_or(SYSTEM, |c| c.0), &stack[..depth]);
    }
    if let Some((number, since)) = call {
        record.count(number, now().saturating_sub(since));
    }
}

#[inline]
pub(super) fn call_begins(regs: impl FnOnce() -> Regs, call: u32) {
    if active() {
        charge(&regs(), Some(call), false);
    }
}

#[inline]
pub(super) fn returns(regs: impl FnOnce() -> Regs, after_call: bool) {
    if active() {
        charge(&regs(), None, after_call);
    }
}

/// The memory of the process is about to go, and with it the names.
pub(super) fn ends(space: PhysAddr) {
    if active() {
        remember_files(space);
    }
}

/// Follow the saved frame pointers. Code that was built without them gives
/// only the innermost addresses.
fn walk(space: PhysAddr, regs: &Regs, out: &mut [u64; MAX_DEPTH]) -> usize {
    let word = if regs.cs == 0x1b { 4 } else { 8 };
    let read = |addr: u64| {
        let mut data = [0; 8];
        if addr % word != 0 || addr >= USER_END {
            return None;
        }
        for _ in 0..1000 {
            match access(space.as_u64(), addr, &mut data[..word as usize], false) {
                Access::Done => return Some(u64::from_le_bytes(data)),
                Access::Busy => core::hint::spin_loop(),
                _ => return None,
            }
        }
        None
    };
    out[0] = regs.rip;
    let mut n = 1;
    let mut frame = regs.rbp;
    let mut above = regs.rsp;
    let next = |frame: u64, above: u64| {
        (frame >= above && frame - above < 8 << 20).then(|| Some((read(frame)?, read(frame + word)?))).flatten()
    };
    let first = next(frame, above);
    // A short function has no frame of its own. Its caller is on the stack.
    if let Some(caller) = read(regs.rsp).filter(|&a| Some(a) != first.map(|f| f.1) && follows_call(space, a)) {
        out[n] = caller;
        n += 1;
    }
    while n < MAX_DEPTH {
        let Some((up, caller)) = next(frame, above) else { break };
        if caller < 4096 || caller >= USER_END {
            break;
        }
        out[n] = caller;
        n += 1;
        above = frame + word;
        frame = up;
    }
    n
}

fn follows_call(space: PhysAddr, addr: u64) -> bool {
    let mut code = [0; 5];
    if addr < 4096 || addr >= USER_END || addr % 4096 < 5 {
        return false;
    }
    if access(space.as_u64(), addr - 5, &mut code, false) != Access::Done {
        return false;
    }
    // CALL with a distance, through a register, and through memory.
    let indirect = |i: usize| code[i] == 0xFF && code[i + 1] >> 3 & 7 == 2;
    code[0] == 0xE8 || code[0] == INT3 || indirect(3) || indirect(2)
}

// ---- Calls of the debugger ----

/// Start again or stop. The samples of a stopped recording are gone.
pub fn switch(tid: u32, on: bool) -> bool {
    let mut new = None;
    if on {
        new = Recording::new();
        if new.is_none() {
            return false;
        }
    }
    let old = session(tid, |s| core::mem::replace(&mut s.record, new));
    // Large buffers are released without the lock.
    old.is_some()
}

/// Takes whole samples out, up to `max` bytes.
pub fn samples(tid: u32, max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(max.min(BUFFER));
    session(tid, |s| {
        let record = s.record.as_mut()?;
        let head = core::mem::size_of::<Sample>();
        let mut end = 0;
        while let Some(depth) = record.samples.get(end + head - 4..end + head) {
            let depth = u32::from_le_bytes([depth[0], depth[1], depth[2], depth[3]]) as usize;
            let next = end + head + depth * 8;
            if next > out.capacity() {
                break;
            }
            end = next;
        }
        out.extend_from_slice(&record.samples[..end]);
        record.samples.drain(..end);
        Some(())
    })??;
    Some(out)
}

/// Milliseconds that did not fit, then the totals of all system calls.
pub fn totals(tid: u32) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(8 + MAX_CALLS * core::mem::size_of::<Total>());
    session(tid, |s| {
        let record = s.record.as_ref()?;
        out.extend_from_slice(&(record.lost as u64).to_le_bytes());
        // SAFETY: `Total` has no padding.
        out.extend_from_slice(unsafe {
            core::slice::from_raw_parts(record.calls.as_ptr().cast::<u8>(), core::mem::size_of_val(&record.calls[..]))
        });
        Some(())
    })??;
    Some(out)
}

/// Number and name of every call so far, one line each, for a native program.
pub fn names(tid: u32) -> Option<String> {
    let calls = session(tid, |s| s.record.as_ref().map(|r| r.calls.iter().map(|c| c.call).collect::<Vec<_>>()))??;
    Some(calls.iter().map(|&c| format!("{c} {}\n", crate::syscall::table::syscall_name(c))).collect())
}

/// The mapped program files of a Linux process, one line each: first and last
/// address, offset in the file, name.
pub fn files(tid: u32) -> Option<String> {
    let space = session(tid, |s| s.space)?;
    remember_files(space);
    session(tid, |s| s.record.as_ref().map(|r| r.files.clone()))?
}

fn remember_files(space: PhysAddr) {
    let mut maps = Default::default();
    crate::memory::vma::edit_maps(space, |m| maps = m.clone());
    let mut text = String::new();
    for region in maps.regions {
        const EXECUTABLE: u32 = 4;
        let Some(name) = region.name.as_deref().filter(|_| region.prot as u32 & EXECUTABLE != 0) else { continue };
        text.push_str(&format!("{:x} {:x} {:x} {}\n", region.start, region.end, region.offset, name));
    }
    if text.is_empty() {
        return;
    }
    let mut state = STATE.lock();
    if let Some(record) = state.of_space(space).and_then(|s| s.record.as_mut()) {
        record.files = text;
    }
}
