//! What the kernel knows of the translator of an x64 process. The program and
//! its translator share one address space. An x64 program may not free, change
//! or replace the memory of the translator by mistake. This is no security
//! boundary, since the program can write there.

use super::super::*;
use crate::task::scheduler;
use core::sync::atomic::{AtomicBool, Ordering};

type Range = (u64, u64);

#[derive(Default)]
pub(in crate::syscall::windows) struct Host {
    /// The ARM64 program, empty in every other process
    program: Range,
    stack: Range,
    /// What it reserved or mapped itself
    kept: Vec<Range>,
}

impl Host {
    fn holds(range: Range, address: u64) -> Option<Range> {
        (range.0 <= address && address < range.1).then_some(range)
    }

    /// No list of modules has it, but queries show that its place is taken.
    pub(in crate::syscall::windows) fn program(&self, address: u64) -> Option<Range> {
        Self::holds(self.program, address)
    }

    pub(in crate::syscall::windows) fn stack(&self, address: u64) -> Option<Range> {
        Self::holds(self.stack, address)
    }

    /// Code of the loader itself. The translator runs only what a query shows
    /// to be executable.
    pub(in crate::syscall::windows) fn code(&self, page: u64) -> bool {
        self.program.1 != 0 && crate::task::loader::is_windows_loader_code(page)
    }
}

/// So programs for ARM64 never look for a translator before the first one runs.
static USED: AtomicBool = AtomicBool::new(false);

const STATUS_UNABLE_TO_FREE_VM: u32 = 0xc000_001a;
const STATUS_INVALID_PAGE_PROTECTION: u32 = 0xc000_0045;
const ERROR_INVALID_ADDRESS: u32 = 487;
const RELEASE: u64 = 0x8000;

pub(crate) fn install(pd: u64, program: Range, stack: Range) {
    USED.store(true, Ordering::Release);
    if let Some(process) = WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd) {
        process.host = Host { program, stack, kept: Vec::new() };
    }
}

fn with<T>(f: impl FnOnce(&mut Host) -> T) -> Option<T> {
    if !USED.load(Ordering::Acquire) {
        return None;
    }
    let pd = scheduler::current_thread_page_directory()?.as_u64();
    let mut processes = WXE_PROCESSES.lock();
    let host = &mut processes.iter_mut().find(|p| p.pd == pd)?.host;
    (host.program.1 != 0).then(|| f(host))
}

/// Whether a translator runs the current program.
pub(crate) fn present() -> bool {
    with(|_| ()).is_some()
}

/// Whether this instruction belongs to the ARM64 program.
pub(in crate::syscall::windows) fn contains(entry: u64) -> bool {
    with(|host| host.program(entry).is_some()).unwrap_or(false)
}

/// Before a call of the translator itself: what it gives back is not kept,
/// since another thread may get the place at once. The answer goes to `remember`.
pub(in crate::syscall::windows) fn forget(service: u32, x: &[u64; 31]) -> Option<Range> {
    if !matches!(service, WXE_NT_FREE_VIRTUAL_MEMORY | sections::UNMAP) || !present() {
        return None;
    }
    let base = match service {
        sections::UNMAP => Some(x[0]),
        _ if x[3] == RELEASE => read_user_u64(x[1]),
        _ => None,
    };
    with(|host| {
        let at = host.kept.iter().position(|range| Some(range.0) == base)?;
        Some(host.kept.swap_remove(at))
    })?
}

/// After a call of the translator itself: what it got is kept, and also what
/// it could not give back.
pub(in crate::syscall::windows) fn remember(service: u32, x: &[u64; 31], result: u64, forgotten: Option<Range>) {
    if !matches!(service, WXE_NT_ALLOCATE_VIRTUAL_MEMORY | sections::MAP | sections::MAP_AT)
        && forgotten.is_none() || !present()
    {
        return;
    }
    let range = match service {
        WXE_NT_FREE_VIRTUAL_MEMORY if result as u32 != 0 => forgotten,
        sections::UNMAP if result == 0 => forgotten,
        WXE_NT_ALLOCATE_VIRTUAL_MEMORY if result as u32 == 0 => {
            read_user_u64(x[1]).zip(read_user_u64(x[3])).and_then(|(base, size)| Some((base, base.checked_add(size)?)))
        }
        sections::MAP | sections::MAP_AT if result != 0 => scheduler::current_thread_page_directory()
            .and_then(|pd| sections::view_end(pd.as_u64(), result))
            .map(|(end, _)| (result, end)),
        _ => None,
    };
    let Some(range) = range else { return };
    with(|host| {
        if !host.kept.iter().any(|known| known.0 <= range.0 && range.1 <= known.1) {
            host.kept.push(range);
        }
    });
}

/// Answer to an x64 program that wants to change memory of the translator.
pub(in crate::syscall::windows) fn refuse(service: u32, r10: u64, rdx: u64, r8: u64, r9: u64) -> Option<u64> {
    let (base, size, answer) = match service {
        WXE_NT_ALLOCATE_VIRTUAL_MEMORY => (read_user_u64(rdx)?, read_user_u64(r9)?, STATUS_CONFLICTING_ADDRESSES),
        WXE_NT_FREE_VIRTUAL_MEMORY => (read_user_u64(rdx)?, read_user_u64(r8)?, STATUS_UNABLE_TO_FREE_VM),
        WXE_NT_PROTECT_VIRTUAL_MEMORY => (read_user_u64(rdx)?, read_user_u64(r8)?, STATUS_INVALID_PAGE_PROTECTION),
        sections::UNMAP => (r10, 1, 0),
        _ => return None,
    };
    // Zero is no place but the wish for any free one.
    if service == WXE_NT_ALLOCATE_VIRTUAL_MEMORY && base == 0 {
        return None;
    }
    let end = base.saturating_add(size.max(1));
    let touched = |range: &Range| range.0 < end && base < range.1;
    if !with(|host| touched(&host.program) || touched(&host.stack) || host.kept.iter().any(touched))? {
        return None;
    }
    if service == sections::UNMAP {
        write_user_u32(last_error_address(), ERROR_INVALID_ADDRESS);
    }
    Some(u64::from(answer))
}
