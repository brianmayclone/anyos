//! Page faults that a new page, a private copy or the end of a copy resolves.

use super::exceptions::{ExceptionFrame, EC_DATA_ABORT_LOWER, EC_DATA_ABORT_SAME, EC_INST_ABORT_LOWER};
use crate::arch::hal;
use crate::memory::{pager, user_copy, virtual_mem};
use crate::task::{dll, scheduler};

/// What the processor says about a failed access.
struct Access {
    user: bool,
    write: bool,
    /// There is no page. Otherwise the page does not allow the access.
    missing: bool,
}

impl Access {
    /// None if new or other pages cannot help.
    fn of(esr: u64) -> Option<Self> {
        let class = (esr >> 26 & 0x3F) as u32;
        let data = class == EC_DATA_ABORT_LOWER || class == EC_DATA_ABORT_SAME;
        // Cache maintenance counts as a write there, but changes nothing.
        let maintenance = esr & 1 << 8 != 0;
        Some(Self {
            user: class == EC_DATA_ABORT_LOWER || class == EC_INST_ABORT_LOWER,
            write: data && esr & 1 << 6 != 0 && !maintenance,
            missing: match esr & 0x3C {
                0x04 => true,
                0x0C => false,
                _ => return None,
            },
        })
    }
}

/// Whether the instruction can run again, or the kernel continues elsewhere.
/// Interrupts are off. The order is the same as on x86-64.
pub(super) fn resolve(frame: &mut ExceptionFrame, esr: u64, addr: u64) -> bool {
    let Some(access) = Access::of(esr) else { return false };
    if access.user {
        of_program(&access, addr)
    } else {
        of_kernel(&access, frame, addr)
    }
}

fn of_program(access: &Access, addr: u64) -> bool {
    scheduler::stop_retired_user_thread();
    // While another thread forks, wait and run the instruction again.
    let Some(change) = virtual_mem::LayoutChange::for_user_fault() else { return true };
    let handled = if access.missing && virtual_mem::user_page_present(addr, false) {
        // Another processor just changed this page. If the access is still
        // not allowed, the next fault says so.
        true
    } else if access.missing {
        // Pages from a disk need interrupts. The address is already saved.
        hal::enable_interrupts();
        pager::reclaim_if_low(addr);
        let mapped = virtual_mem::handle_user_mmap_demand_page(addr);
        hal::disable_interrupts();
        mapped || dll::handle_dll_demand_page(addr)
    } else {
        access.write && virtual_mem::handle_cow_fault(addr, true)
    };
    drop(change);
    // The program may have ended meanwhile.
    scheduler::stop_retired_user_thread();
    handled
}

/// The kernel uses memory of a program.
fn of_kernel(access: &Access, frame: &mut ExceptionFrame, addr: u64) -> bool {
    const IRQ_MASKED: u64 = 1 << 7;
    let patient = frame.spsr_el1 & IRQ_MASKED == 0;
    if access.missing {
        if virtual_mem::user_page_present(addr, false)
            || virtual_mem::handle_returned_page(addr, patient)
            || dll::handle_dll_demand_page(addr)
        {
            return true;
        }
    } else if access.write && virtual_mem::handle_cow_fault(addr, patient) {
        return true;
    }
    // Nothing brings this page back: the copy reports it to its caller.
    let Some(next) = user_copy::after_fault(frame.elr_el1, addr) else { return false };
    frame.elr_el1 = next;
    true
}
