//! NtQuerySystemInformation class 8, the times of every processor.

use super::{write_user_u32, STATUS_ACCESS_VIOLATION, STATUS_SUCCESS};

/// SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: idle, kernel and user time in
/// 100 ns, then DPC and interrupt times and a count that are not known here.
/// Kernel time includes idle time. The scheduler does not split busy time by
/// processor, so all of it counts as user time.
pub(super) fn query(out: u64, length: u32, returned: u64) -> u32 {
    const ENTRY: usize = 48;
    let count = (crate::arch::hal::cpu_count() as usize).clamp(1, 64);
    let fit = count.min(length as usize / ENTRY);
    let used = if fit == 0 { count } else { fit } * ENTRY;
    if returned != 0 && !write_user_u32(returned, used as u32) {
        return STATUS_ACCESS_VIOLATION;
    }
    if fit == 0 {
        return 0xc0000004; // STATUS_INFO_LENGTH_MISMATCH
    }
    let tick = 10_000_000 / crate::arch::hal::timer_frequency_hz().max(1);
    for cpu in 0..fit {
        let idle = crate::task::scheduler::per_cpu_idle_ticks(cpu);
        let busy = crate::task::scheduler::per_cpu_total_ticks(cpu).saturating_sub(idle);
        let mut entry = [0u8; ENTRY];
        entry[0..8].copy_from_slice(&(idle as u64 * tick).to_le_bytes());
        entry[8..16].copy_from_slice(&(idle as u64 * tick).to_le_bytes());
        entry[16..24].copy_from_slice(&(busy as u64 * tick).to_le_bytes());
        let Some(to) = out.checked_add((cpu * ENTRY) as u64) else { return STATUS_ACCESS_VIOLATION };
        if !crate::syscall::handlers::helpers::copy_to_user_bytes(to, &entry, ENTRY) {
            return STATUS_ACCESS_VIOLATION;
        }
    }
    STATUS_SUCCESS
}
