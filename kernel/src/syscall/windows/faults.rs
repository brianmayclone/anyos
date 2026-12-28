// SPDX-License-Identifier: MIT
//! Processor exceptions of Windows threads and the reserve of their stacks.
//!
//! The kernel only describes what happened. A dispatcher in the process walks
//! the handlers in ring 3. Every stack ends with a guard page above a reserve:
//! the first access opens the page and becomes STATUS_STACK_OVERFLOW, whose
//! handlers then run on the reserve.
use super::{current_process_pd, resolve_user_export_by_name, write_user_u32, write_user_u64, WXE_PROCESSES, PAGE_SIZE};
use crate::memory::virtual_mem as vm;
use crate::syscall::handlers::helpers;
use crate::task::{abi::AbiPersonality, scheduler};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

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
}

impl StackGuard {
    pub fn new(teb: u64, (low, high): (u64, u64), compat: bool) -> Arc<Self> {
        Arc::new(Self {
            teb, low, high, compat,
            page: AtomicU64::new(initial_guard(low)),
            guarantee: AtomicU32::new(0),
            unhandled: AtomicU64::new(NOWHERE),
            code: AtomicU32::new(0),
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

include!("faults/vectors.rs");
#[cfg(target_arch = "x86_64")]
include!("faults/x86.rs");
#[cfg(target_arch = "aarch64")]
pub(super) mod translated;
#[cfg(target_arch = "aarch64")]
include!("faults/arm64.rs");
