//! An acknowledged barrier on every online CPU. No lock is held while
//! waiting. Concurrent requests may share an interrupt, since each answer
//! covers all requests published before the handler read the generation.
use super::{exceptions, generic_timer, smp};
use crate::arch::hal;
use core::sync::atomic::{AtomicU64, Ordering};

const SGI: u32 = 2;
static REQUEST: AtomicU64 = AtomicU64::new(0);
static DONE: [AtomicU64; smp::MAX_CPUS] = [const { AtomicU64::new(0) }; smp::MAX_CPUS];

pub(crate) fn init() {
    exceptions::register_irq(SGI, answer);
}

fn serialize() {
    // SAFETY: complete prior memory operations and synchronize the
    // instruction stream, including for PRIVATE_EXPEDITED_SYNC_CORE.
    unsafe { core::arch::asm!("dsb ish", "isb", options(nostack, preserves_flags)) }
}

/// Runs with IRQs masked, so each slot has exactly one writer.
fn answer() {
    let cpu = smp::current_cpu_id();
    let seen = REQUEST.load(Ordering::Acquire);
    serialize();
    DONE[cpu].store(seen, Ordering::Release);
}

pub(crate) fn synchronize() -> bool {
    if !hal::interrupts_enabled() {
        return false;
    }
    let count = smp::cpu_count();
    if !(1..=DONE.len()).contains(&count) {
        return false;
    }
    let ticket = REQUEST.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    // Keep the sender on one CPU between broadcast and local answer.
    // ICC_SGI1R_EL1.IRM targets all other cores, across affinity groups.
    let saved = hal::save_and_disable_interrupts();
    if count > 1 {
        let broadcast = (1u64 << 40) | (u64::from(SGI) << 24);
        // SAFETY: GICv3 Group 1 and this SGI are enabled at CPU startup.
        unsafe {
            core::arch::asm!(
                "dsb ishst", "msr icc_sgi1r_el1, {}", "isb",
                in(reg) broadcast, options(nostack, preserves_flags)
            );
        }
    }
    answer();
    hal::restore_interrupt_state(saved);

    // A stalled CPU must never produce a successful barrier. Bound the
    // entire wait to one second, with IRQ delivery enabled throughout.
    let start = generic_timer::read_counter();
    let limit = u64::from(generic_timer::frequency());
    for slot in &DONE[..count] {
        while (slot.load(Ordering::Acquire).wrapping_sub(ticket) as i64) < 0 {
            if generic_timer::read_counter().wrapping_sub(start) >= limit {
                return false;
            }
            core::hint::spin_loop();
        }
    }
    serialize();
    true
}
