// SPDX-License-Identifier: MIT
//! Processor exceptions of Windows threads and the reserve of their stacks.
//!
//! The kernel only describes what happened. A dispatcher in the process walks
//! the handlers in ring 3. Every stack ends with a guard page above a reserve:
//! the first access opens the page and becomes STATUS_STACK_OVERFLOW, whose
//! handlers then run on the reserve.
use super::{current_process_pd, resolve_user_export_by_name, write_user_u32, write_user_u64, WXE_PROCESSES, PAGE_SIZE};
use crate::arch::x86::idt::InterruptFrame;
use crate::memory::virtual_mem as vm;
use crate::syscall::handlers::helpers;
use crate::task::{abi::AbiPersonality, scheduler};
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub(super) const SERVICE: u32 = 0x0319;

/// Room for the dispatcher itself. SetThreadStackGuarantee adds to it.
const RESERVE: u64 = 3 * PAGE_SIZE;

pub(crate) const fn initial_guard(low: u64) -> u64 {
    low + RESERVE
}

/// Take away all access. The page must exist for that: the first access to one
/// that is still missing would add it, with access.
pub(super) fn close_page(page: u64) -> bool {
    helpers::is_user_range_writable(page, 8) && vm::protect_user_pages(page, page + PAGE_SIZE, 0)
}

/// The same for a stack that no thread runs on yet.
pub(super) fn close_new_page(page: u64) -> bool {
    helpers::is_user_range_writable(page, 8) && vm::protect_untouched_pages(page, page + PAGE_SIZE, 0)
}

pub(super) struct StackGuard {
    teb: u64,
    low: u64,
    high: u64,
    compat: bool,
    /// Guard page, or zero after an overflow until the runtime arms it again
    page: AtomicU64,
    guarantee: AtomicU32,
    /// Nobody handled the exception at this instruction. Its repetition is
    /// reported and ends the process like any other fault.
    unhandled: AtomicU64,
    /// Code of the last exception, the end code of a process that crashes.
    code: AtomicU32,
    /// The program did not get the last exception, so `code` ends it. An
    /// exception that a handler has dealt with says nothing about a later end.
    fatal: AtomicBool,
}

impl StackGuard {
    pub fn new(teb: u64, (low, high): (u64, u64), compat: bool) -> Arc<Self> {
        Arc::new(Self {
            teb, low, high, compat,
            page: AtomicU64::new(initial_guard(low)),
            guarantee: AtomicU32::new(0),
            unhandled: AtomicU64::new(NOWHERE),
            code: AtomicU32::new(0),
            fatal: AtomicBool::new(false),
        })
    }

    pub fn page(&self) -> u64 {
        self.page.load(Ordering::Acquire)
    }

    fn set_limit(&self, limit: u64) -> bool {
        if self.compat {
            write_user_u32(self.teb + 8, limit as u32)
        } else {
            write_user_u64(self.teb + 16, limit)
        }
    }

    /// Place the guard page for `guarantee` bytes below the current frame.
    fn arm(&self, guarantee: u32, sp: u64) -> bool {
        let size = (u64::from(guarantee) + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let page = initial_guard(self.low) + size;
        // Neither the caller's frame nor the page below it may be in the way.
        if page + 3 * PAGE_SIZE > sp || sp >= self.high {
            return false;
        }
        let old = self.page();
        if old != page {
            if !close_page(page) {
                return false;
            }
            self.page.store(page, Ordering::Release);
            if old != 0 {
                vm::protect_user_pages(old, old + PAGE_SIZE, 3);
            }
        }
        self.set_limit(page + PAGE_SIZE)
    }

    fn overflow(&self, address: u64) -> bool {
        let page = address & !(PAGE_SIZE - 1);
        if page == 0 || self.page.compare_exchange(page, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return false;
        }
        vm::protect_user_pages(page, page + PAGE_SIZE, 3) && self.set_limit(self.low)
    }
}

fn current() -> Option<Arc<StackGuard>> {
    let pd = current_process_pd()?;
    let tid = scheduler::current_tid();
    let processes = WXE_PROCESSES.lock();
    let process = processes.iter().find(|p| p.pd == pd)?;
    Some(process.workers.guard(tid).unwrap_or_else(|| process.main_guard.clone()))
}

/// 0: raise the guarantee and return the previous one, or -1 if it does not
/// fit. 1: arm the guard page again. 2: the exception at `value` is unhandled.
pub(super) fn service(op: u64, value: u64, sp: u64) -> u64 {
    let Some(guard) = current() else { return u64::from(u32::MAX) };
    let previous = guard.guarantee.load(Ordering::Acquire);
    match op {
        0 => {
            let value = value as u32;
            if value > previous {
                // An open guard page takes the new size when it is armed.
                let fits = u64::from(value) < guard.high - guard.low;
                if !fits || guard.page() != 0 && !guard.arm(value, sp) {
                    return u64::from(u32::MAX);
                }
                guard.guarantee.store(value, Ordering::Release);
            }
            u64::from(previous)
        }
        1 => guard.arm(previous, sp) as u64,
        2 => {
            guard.unhandled.store(value, Ordering::Release);
            1
        }
        _ => 0,
    }
}

/// No instruction is marked. Zero is a valid target of a bad call.
const NOWHERE: u64 = u64::MAX;

const ACCESS_VIOLATION: u32 = 0xc0000005;
/// A page of a mapped file could not be read.
const IN_PAGE_ERROR: u32 = 0xc0000006;
const STACK_OVERFLOW: u32 = 0xc00000fd;
/// STATUS_STACK_BUFFER_OVERRUN, which Windows reports for every INT 29h.
const FAIL_FAST: u32 = 0xc0000409;

/// Exception code, distance from the reported to the saved instruction,
/// number of parameters and the parameters.
type Description = (u32, u64, u32, [u64; 2]);

fn describe(vector: u64, error: u64, address: u64) -> Option<Description> {
    Some(match vector {
        0 => (0xc0000094, 0, 0, [0; 2]),
        1 => (0x80000004, 0, 0, [0; 2]),
        3 => (0x80000003, 1, 1, [0; 2]),
        6 => (0xc000001d, 0, 0, [0; 2]),
        13 => (ACCESS_VIOLATION, 0, 2, [0, u64::MAX]),
        14 => {
            let access = if error & 16 != 0 { 8 } else { error >> 1 & 1 };
            (ACCESS_VIOLATION, 0, 2, [access, address])
        }
        // The dispatcher finds the cause in the saved floating-point state.
        16 => (0xc0000090, 0, 0, [0; 2]),
        17 => (0x80000002, 0, 0, [0; 2]),
        19 => (0xc00002b5, 0, 2, [0; 2]),
        _ => return None,
    })
}

/// Hand a processor exception to the program. Called last, after demand
/// paging and an attached debugger have declined it.
pub(crate) fn deliver(frame: &mut InterruptFrame, vector: u64, address: u64) -> bool {
    let abi = scheduler::current_thread_abi();
    match (abi, frame.cs) {
        (AbiPersonality::WindowsX86_64, 0x2b) | (AbiPersonality::WindowsI386, 0x1b) => {}
        _ => return false,
    }
    // The fault came from ring 3, so this thread holds no kernel lock. Its
    // stack may have to be paged in.
    crate::arch::hal::enable_interrupts();
    let done = prepare(frame, vector, address).is_some();
    if let Some(guard) = current() {
        guard.fatal.store(!done, Ordering::Release);
    }
    crate::arch::hal::disable_interrupts();
    scheduler::stop_retired_user_thread();
    done
}

/// The current thread ends its process with an exception that nobody handled.
pub(crate) fn crashed() {
    if let Some(guard) = current().filter(|g| g.fatal.load(Ordering::Acquire)) {
        match guard.code.load(Ordering::Acquire) {
            0 => {}
            code => {
                super::handles::record_exit(code);
                let Some((pid, _)) = super::handles::current_identity() else { return };
                let parent = scheduler::get_thread_parent_tid(pid);
                let mut list = CRASHED.lock();
                list.retain_others(pid);
                list.put(Crash { child: pid, parent, code });
            }
        }
    }
}

/// End code of a crashed child of the calling process. The scheduler
/// takes a crashed thread from its parent at once, and PE32 programs have no
/// handle of the process that would keep the code.
pub(super) fn child_code(child: u32) -> Option<u32> {
    let (pid, _) = super::handles::current_identity()?;
    CRASHED.lock().0.iter().find(|c| c.child == child && c.parent == pid && child != 0).map(|c| c.code)
}

/// The calling process knows how its child has ended.
pub(super) fn forget_child(child: u32) {
    let Some((pid, _)) = super::handles::current_identity() else { return };
    for crash in CRASHED.lock().0.iter_mut().filter(|c| c.child == child && c.parent == pid) {
        crash.child = 0;
    }
}

#[derive(Clone, Copy)]
struct Crash {
    child: u32,
    parent: u32,
    code: u32,
}

/// The last crashes that no parent has asked for yet, the newest first.
struct Crashes([Crash; 32]);
static CRASHED: Spinlock<Crashes> = Spinlock::new(Crashes([Crash { child: 0, parent: 0, code: 0 }; 32]));

impl Crashes {
    fn retain_others(&mut self, child: u32) {
        for crash in self.0.iter_mut().filter(|c| c.child == child) {
            crash.child = 0;
        }
    }

    fn put(&mut self, crash: Crash) {
        let free = self.0.iter().position(|c| c.child == 0).unwrap_or(self.0.len() - 1);
        self.0.copy_within(..free, 1);
        self.0[0] = crash;
    }
}

/// The verbose log says as much about an exception as the event log of Windows
/// about a crash. Many programs handle such exceptions as part of their work.
fn report(code: u32, ip: u64, args: [u64; 2]) {
    if !crate::drivers::serial::is_verbose() {
        return;
    }
    let Some(pd) = current_process_pd() else { return };
    let (name, at) = {
        let table = WXE_PROCESSES.lock();
        let module = table.iter().find(|p| p.pd == pd).and_then(|p| {
            p.modules.iter().find(|m| ip >= m.base && ip < m.base + u64::from(m.size))
        });
        module.map_or((alloc::string::String::from("no module"), ip), |m| (m.name.clone(), ip - m.base))
    };
    crate::serial_println!("wxe exception: T{} {code:#x} in {name} at {at:#x}, access {} of {:#x}",
        scheduler::current_tid(), args[0], args[1]);
}

fn prepare(frame: &mut InterruptFrame, vector: u64, address: u64) -> Option<()> {
    if vector == 13 && frame.err_code & 2 != 0 {
        // The number of a gate comes from INT n, among them the fail-fast
        // request 0x29. No handler runs, but the parent learns why the process has ended.
        let code = if frame.err_code >> 3 == 0x29 { FAIL_FAST } else { ACCESS_VIOLATION };
        current()?.code.store(code, Ordering::Release);
        return None;
    }
    let guard = current()?;
    let Some((mut code, back, count, args)) = describe(vector, frame.err_code, address) else {
        guard.code.store(0, Ordering::Release);
        return None;
    };
    let ip = frame.rip.wrapping_sub(back);
    if guard.unhandled.swap(NOWHERE, Ordering::AcqRel) == ip {
        return None;
    }
    if vector == 14 && guard.overflow(address) {
        code = STACK_OVERFLOW;
    } else if vector == 14 && frame.err_code & 1 == 0 && crate::memory::vma::lazy_files::allowed(address) {
        code = IN_PAGE_ERROR;
    }
    guard.code.store(code, Ordering::Release);
    report(code, ip, args);
    let flags = frame.rflags & if vector == 1 { !0x100 } else { u64::MAX };
    if guard.compat {
        return super::access32::deliver(frame, (guard.low, guard.high), guard.teb, ip, code, args, flags);
    }
    let entry = {
        let pd = current_process_pd()?;
        let known = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.exception_entry;
        if known != 0 {
            known
        } else {
            let base = super::lookup_current_module_base("wxegdi.dll")?;
            let entry = resolve_user_export_by_name(base, "KiUserExceptionDispatcher", 0)?;
            WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd)?.exception_entry = entry;
            entry
        }
    };
    if frame.rip == entry {
        return None;
    }
    let sp = frame.rsp.checked_sub(64)? & !15;
    let mut packet = [0u8; 64];
    for (slot, value) in packet.chunks_exact_mut(8).zip([
        ip, flags, frame.rsp, u64::from(code), u64::from(count), args[0], args[1], 0,
    ]) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    if !helpers::copy_to_user_bytes(sp, &packet, packet.len()) {
        return None;
    }
    frame.rsp = sp;
    frame.rip = entry;
    frame.rflags &= !(0x100 | 0x400 | 0x40000); // clear TF, DF and AC during dispatch
    Some(())
}
